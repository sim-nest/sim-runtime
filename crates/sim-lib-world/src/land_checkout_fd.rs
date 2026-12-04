// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checkout writes that stay on one opened source directory.
//!
//! The directory is opened with `O_DIRECTORY` and `O_NOFOLLOW`. Operation
//! owned scratch is an unnamed inode. Its retirement is the close of the
//! descriptor this operation holds. An existing directory name stays,
//! including a private replacement. Publication copies bytes from that
//! unnamed inode through a descriptor for the observed target. The observed
//! descriptor stays open, so that inode identity cannot be reused. The store
//! reads that descriptor again immediately before it writes. Another
//! descriptor this process holds for that inode blocks the write. A missing
//! listing, an unreadable directory entry, or an unreadable flag word also
//! stops the write. A descriptor that disappears before its identity is read
//! cannot write, so that descriptor is skipped. An inode
//! that already has a directory link is not published. A hard link discovered
//! before or after the write is restored and reported as an alias. A failed
//! or partial publication restores the prior bytes and reads them back before
//! it returns. A stat failure after the write returns that restore result.
//! Reads beneath the worktree reject a symlink at every component.

#[cfg(test)]
use std::cell::Cell;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::path::Path;

#[cfg(test)]
use rustix::fs::linkat;
use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, ResolveFlags, flock, fstat, open, openat,
    openat2, statat,
};
use rustix::io::Errno;

use super::Stop;

const PARTIAL: &str = ".land-partial";
const TARGET: &str = "a.txt";

pub(super) struct Src {
    fd: OwnedFd,
}

pub(super) struct Root {
    fd: OwnedFd,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Identity {
    pub dev: u64,
    pub ino: u64,
}

pub(super) enum Class {
    Absent,
    File(Vec<u8>),
    Link,
    Alias(Identity),
}

pub(super) enum Target {
    File { bytes: Vec<u8>, pin: File },
    Alias(Identity),
}

pub(super) enum Rel {
    Missing,
    Skipped,
    Bytes(Vec<u8>),
}

pub(super) struct Written {
    file: File,
    dev: u64,
    ino: u64,
}

pub(super) fn open_src(root: &Path) -> Result<Src, Stop> {
    let path = root.join("src");
    match open(
        &path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => Ok(Src { fd }),
        Err(Errno::LOOP) => Err(Stop::Escape),
        Err(Errno::NOTDIR) => {
            let meta = std::fs::symlink_metadata(&path).map_err(|_| Stop::Bound)?;
            if meta.file_type().is_symlink() {
                Err(Stop::Escape)
            } else {
                Err(Stop::Bound)
            }
        }
        Err(err) => Err(stop_io(err)),
    }
}

pub(super) fn open_root(root: &Path) -> Result<Root, Stop> {
    match open(
        root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => Ok(Root { fd }),
        Err(Errno::LOOP) | Err(Errno::XDEV) => Err(Stop::Escape),
        Err(err) => Err(stop_io(err)),
    }
}

pub(super) fn class_partial(src: &Src) -> Result<Class, Stop> {
    let stat = match statat(&src.fd, PARTIAL, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(Errno::NOENT) => return Ok(Class::Absent),
        Err(err) => return Err(stop_io(err)),
    };
    match classify(&stat) {
        Kind::Link => Ok(Class::Link),
        Kind::Other => Err(Stop::Bound),
        Kind::Alias => Ok(Class::Alias(identity(&stat))),
        Kind::File => {
            let (bytes, again) = read_fd(src, PARTIAL)?;
            match classify(&again) {
                Kind::File => Ok(Class::File(bytes)),
                Kind::Link => Ok(Class::Link),
                Kind::Alias => Ok(Class::Alias(identity(&again))),
                Kind::Other => Err(Stop::Bound),
            }
        }
    }
}

/// Classifies `.land-partial` and leaves every directory name in place.
pub(super) fn retain_existing(src: &Src) -> Result<(), Stop> {
    match class_partial(src)? {
        Class::Link => Err(Stop::Escape),
        Class::Alias(_) => Err(Stop::Alias),
        Class::File(prior) if super::private_bytes(&prior) => Err(Stop::Leak),
        Class::File(_) | Class::Absent => Ok(()),
    }
}

pub(super) fn write_partial(src: &Src, bytes: &[u8]) -> Result<Written, Stop> {
    retain_existing(src)?;
    let file = unnamed(src, bytes)?;
    let stat = fstat(&file).map_err(stop_io)?;
    Ok(Written {
        file,
        dev: stat.st_dev,
        ino: stat.st_ino,
    })
}

pub(super) fn hold_closed(src: &Src, bytes: &[u8]) -> Result<(), Stop> {
    drop(unnamed(src, bytes)?);
    Ok(())
}

/// Classifies `a.txt` before reading it. A hard link returns [`Target::Alias`]
/// with no byte scan. A regular file keeps its descriptor open.
pub(super) fn class_target(src: &Src) -> Result<Target, Stop> {
    let (mut file, stat) = open_target(src, OFlags::RDONLY)?;
    match classify(&stat) {
        Kind::Link => Err(Stop::Escape),
        Kind::Other => Err(Stop::Bound),
        Kind::Alias => Ok(Target::Alias(identity(&stat))),
        Kind::File => {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
            let again = fstat(&file).map_err(stop_io)?;
            match classify(&again) {
                Kind::File => Ok(Target::File { bytes, pin: file }),
                Kind::Alias => Ok(Target::Alias(identity(&again))),
                Kind::Link => Err(Stop::Escape),
                Kind::Other => Err(Stop::Bound),
            }
        }
    }
}

#[cfg(test)]
pub(super) fn target_gate(src: &Src) -> Result<File, Stop> {
    let (file, stat) = open_target(src, OFlags::RDONLY)?;
    if !matches!(classify(&stat), Kind::File) {
        return Err(kind_stop(&stat));
    }
    Ok(file)
}

/// Reads one worktree-relative file. A skipped identity is not scanned.
/// `O_NOFOLLOW` applies to every component.
pub(super) fn read_rel(root: &Root, rel: &str, skip: &[Identity]) -> Result<Rel, Stop> {
    let Some(mut file) = open_maybe(&root.fd, rel, OFlags::RDONLY)? else {
        return Ok(Rel::Missing);
    };
    let stat = fstat(&file).map_err(stop_io)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(Stop::Bound);
    }
    let id = identity(&stat);
    if skipped(skip, id) {
        return Ok(Rel::Skipped);
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let again = fstat(&file).map_err(stop_io)?;
    if skipped(skip, identity(&again)) {
        return Ok(Rel::Skipped);
    }
    if again.st_dev != stat.st_dev || again.st_ino != stat.st_ino {
        return Err(Stop::Bound);
    }
    Ok(Rel::Bytes(bytes))
}

pub(super) fn read_name(src: &Src, name: &str) -> Result<Vec<u8>, Stop> {
    let mut file = open_named(&src.fd, name, OFlags::RDONLY)?;
    let stat = fstat(&file).map_err(stop_io)?;
    match classify(&stat) {
        Kind::Link => Err(Stop::Escape),
        Kind::Alias => Err(Stop::Alias),
        Kind::Other => Err(Stop::Bound),
        Kind::File => {
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
            let again = fstat(&file).map_err(stop_io)?;
            match classify(&again) {
                Kind::File => Ok(bytes),
                Kind::Alias => Err(Stop::Alias),
                Kind::Link => Err(Stop::Escape),
                Kind::Other => Err(Stop::Bound),
            }
        }
    }
}

pub(super) fn publish(
    src: &Src,
    written: &Written,
    pin: &File,
    original: &[u8],
    root: &Path,
) -> Result<(), Stop> {
    let live = fstat(&written.file).map_err(stop_io)?;
    if live.st_dev != written.dev || live.st_ino != written.ino || live.st_nlink != 0 {
        return Err(Stop::Bound);
    }
    install(src, &written.file, pin, original, root)
}

pub(super) fn unnamed(src: &Src, bytes: &[u8]) -> Result<File, Stop> {
    let fd = openat(
        &src.fd,
        ".",
        OFlags::RDWR | OFlags::TMPFILE | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o644),
    )
    .map_err(stop_io)?;
    let mut file = File::from(fd);
    file.write_all(bytes).map_err(|_| Stop::Bound)?;
    Ok(file)
}

#[cfg(test)]
pub(super) fn pin(src: &Src, file: &File, name: &str) -> Result<(), Stop> {
    linkat(file, "", &src.fd, name, AtFlags::EMPTY_PATH).map_err(stop_io)
}

pub(super) fn install(
    src: &Src,
    held: &File,
    pin: &File,
    original: &[u8],
    root: &Path,
) -> Result<(), Stop> {
    let plan = held_plan(held)?;
    write_observed(src, pin, original, &plan, root)
}

enum Kind {
    File,
    Link,
    Alias,
    Other,
}

fn classify(stat: &rustix::fs::Stat) -> Kind {
    let kind = FileType::from_raw_mode(stat.st_mode);
    if kind.is_symlink() {
        Kind::Link
    } else if kind.is_file() && stat.st_nlink == 1 {
        Kind::File
    } else if kind.is_file() {
        Kind::Alias
    } else {
        Kind::Other
    }
}

fn identity(stat: &rustix::fs::Stat) -> Identity {
    Identity {
        dev: stat.st_dev,
        ino: stat.st_ino,
    }
}

#[cfg(test)]
fn kind_stop(stat: &rustix::fs::Stat) -> Stop {
    match classify(stat) {
        Kind::Link => Stop::Escape,
        Kind::Alias => Stop::Alias,
        Kind::File | Kind::Other => Stop::Bound,
    }
}

fn skipped(skip: &[Identity], id: Identity) -> bool {
    skip.contains(&id)
}

fn read_fd(src: &Src, name: &str) -> Result<(Vec<u8>, rustix::fs::Stat), Stop> {
    let mut file = open_named(&src.fd, name, OFlags::RDONLY)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let stat = fstat(&file).map_err(stop_io)?;
    Ok((bytes, stat))
}

fn open_target(src: &Src, flags: OFlags) -> Result<(File, rustix::fs::Stat), Stop> {
    let file = open_named(&src.fd, TARGET, flags)?;
    let stat = fstat(&file).map_err(stop_io)?;
    Ok((file, stat))
}

fn open_named(dir: &OwnedFd, name: &str, flags: OFlags) -> Result<File, Stop> {
    match open_maybe(dir, name, flags)? {
        Some(file) => Ok(file),
        None => Err(Stop::Bound),
    }
}

fn open_maybe<D: AsFd>(dir: D, name: &str, flags: OFlags) -> Result<Option<File>, Stop> {
    if !relative_parts(name) {
        return Err(Stop::Escape);
    }
    match openat2(
        dir,
        name,
        flags | OFlags::CLOEXEC | OFlags::NOFOLLOW,
        Mode::empty(),
        ResolveFlags::NO_SYMLINKS | ResolveFlags::BENEATH,
    ) {
        Ok(fd) => Ok(Some(File::from(fd))),
        Err(Errno::NOENT) => Ok(None),
        Err(err) => Err(stop_io(err)),
    }
}

fn relative_parts(path: &str) -> bool {
    let mut seen = false;
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return false;
        }
        seen = true;
    }
    seen
}

fn held_plan(held: &File) -> Result<Vec<u8>, Stop> {
    let stat = fstat(held).map_err(stop_io)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() || stat.st_nlink != 0 {
        return Err(Stop::Bound);
    }
    let mut file = held.try_clone().map_err(|_| Stop::Bound)?;
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let again = fstat(&file).map_err(stop_io)?;
    if again.st_dev != stat.st_dev || again.st_ino != stat.st_ino || again.st_nlink != 0 {
        return Err(Stop::Bound);
    }
    Ok(bytes)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Interval {
    BeforeApply,
    BeforeClass,
    BeforeStore,
    AfterRead,
    AfterStore,
}

pub(super) enum PinClass {
    Single,
    Aliased,
    Unlinked,
}

pub(super) fn class_pin(pin: &File) -> Result<PinClass, Stop> {
    let stat = fstat(pin).map_err(stop_io)?;
    if stat.st_nlink == 1 {
        Ok(PinClass::Single)
    } else if stat.st_nlink > 1 {
        Ok(PinClass::Aliased)
    } else if stat.st_nlink == 0 {
        Ok(PinClass::Unlinked)
    } else {
        Err(Stop::Bound)
    }
}

#[cfg(test)]
type Armed = (Interval, fn(&Path));

#[cfg(test)]
thread_local! {
    static INTERVAL: Cell<Option<Armed>> = Cell::new(None);
    static FAIL_AFTER_FSTAT: Cell<bool> = const { Cell::new(false) };
    static FAIL_HOLDER_DIR: Cell<bool> = const { Cell::new(false) };
    static FAIL_HOLDER_ENTRY: Cell<bool> = const { Cell::new(false) };
    static FAIL_FDINFO: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
pub(super) fn arm_interval(when: Interval, hook: fn(&Path)) {
    INTERVAL.with(|slot| slot.set(Some((when, hook))));
}

#[cfg(test)]
pub(super) fn clear_interval() {
    INTERVAL.with(|slot| slot.set(None));
    FAIL_AFTER_FSTAT.with(|slot| slot.set(false));
    FAIL_HOLDER_DIR.with(|slot| slot.set(false));
    FAIL_HOLDER_ENTRY.with(|slot| slot.set(false));
    FAIL_FDINFO.with(|slot| slot.set(false));
}

#[cfg(test)]
pub(super) fn arm_holder_dir_failure() {
    FAIL_HOLDER_DIR.with(|slot| slot.set(true));
}

#[cfg(test)]
pub(super) fn arm_holder_entry_failure() {
    FAIL_HOLDER_ENTRY.with(|slot| slot.set(true));
}

#[cfg(test)]
pub(super) fn arm_fdinfo_failure() {
    FAIL_FDINFO.with(|slot| slot.set(true));
}

#[cfg(test)]
pub(super) fn arm_fstat_failure() {
    FAIL_AFTER_FSTAT.with(|slot| slot.set(true));
}

pub(super) fn fire(root: &Path, when: Interval) {
    #[cfg(test)]
    INTERVAL.with(|slot| {
        if let Some((active, hook)) = slot.get()
            && active == when
        {
            slot.set(None);
            hook(root);
        }
    });
    #[cfg(not(test))]
    {
        let _ = (root, when);
    }
}

fn write_observed(
    src: &Src,
    pin: &File,
    original: &[u8],
    plan: &[u8],
    root: &Path,
) -> Result<(), Stop> {
    let gate = fstat(pin).map_err(stop_io)?;
    if !FileType::from_raw_mode(gate.st_mode).is_file() {
        return Err(Stop::Bound);
    }
    let mut file = open_named(&src.fd, TARGET, OFlags::RDWR)?;
    flock(&file, FlockOperation::LockExclusive).map_err(stop_io)?;
    fire(root, Interval::BeforeClass);
    decide_target(&mut file, &gate, original)?;
    fire(root, Interval::BeforeStore);
    let decision = decide_target(&mut file, &gate, original)?;
    fire(root, Interval::AfterRead);
    if other_holder(&file, pin)? {
        return Err(Stop::Leak);
    }
    if store_plan(&mut file, plan).is_err() {
        leave_prior(&mut file, &decision)?;
        return Err(Stop::Bound);
    }
    fire(root, Interval::AfterStore);
    let after = match fstat_after_store(&file) {
        Ok(stat) => stat,
        Err(_) => {
            return match leave_prior(&mut file, &decision) {
                Ok(()) => Err(Stop::RolledBack),
                Err(stop) => Err(stop),
            };
        }
    };
    if after.st_dev != gate.st_dev || after.st_ino != gate.st_ino {
        leave_prior(&mut file, &decision)?;
        return Err(Stop::Bound);
    }
    if after.st_nlink != 1 {
        leave_prior(&mut file, &decision)?;
        return Err(Stop::Alias);
    }
    if confirmed(&mut file, plan).is_err() {
        leave_prior(&mut file, &decision)?;
        return Err(Stop::Bound);
    }
    Ok(())
}

fn decide_target(
    file: &mut File,
    gate: &rustix::fs::Stat,
    original: &[u8],
) -> Result<Vec<u8>, Stop> {
    let stat = fstat(&*file).map_err(stop_io)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(Stop::Bound);
    }
    if stat.st_nlink != 1 {
        return Err(Stop::Alias);
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let again = fstat(&*file).map_err(stop_io)?;
    if !FileType::from_raw_mode(again.st_mode).is_file() {
        return Err(Stop::Bound);
    }
    if again.st_nlink != 1 {
        return Err(Stop::Alias);
    }
    if again.st_dev != stat.st_dev || again.st_ino != stat.st_ino {
        return Err(Stop::Bound);
    }
    let same = again.st_dev == gate.st_dev && again.st_ino == gate.st_ino;
    if !same {
        if super::private_bytes(&bytes) {
            return Err(Stop::Leak);
        }
        return Err(Stop::Bound);
    }
    if super::private_bytes(&bytes) {
        return Err(Stop::Leak);
    }
    if bytes.as_slice() != original {
        return Err(Stop::Bound);
    }
    Ok(bytes)
}

fn fstat_after_store(file: &File) -> Result<rustix::fs::Stat, Errno> {
    #[cfg(test)]
    if FAIL_AFTER_FSTAT.with(|slot| slot.replace(false)) {
        return Err(Errno::IO);
    }
    fstat(file)
}

fn writable(number: i32) -> Result<bool, Stop> {
    let path = fdinfo_path(number);
    let text = fs::read_to_string(path).map_err(|_| Stop::Bound)?;
    let line = text
        .lines()
        .find(|line| line.starts_with("flags:"))
        .ok_or(Stop::Bound)?;
    let flags = u32::from_str_radix(line.trim_start_matches("flags:").trim(), 8)
        .map_err(|_| Stop::Bound)?;
    let access = flags & 0o3;
    Ok(access == 1 || access == 2)
}

fn fdinfo_path(number: i32) -> String {
    #[cfg(test)]
    if FAIL_FDINFO.with(|slot| slot.replace(false)) {
        return format!("/proc/self/fdinfo-missing/{number}");
    }
    format!("/proc/self/fdinfo/{number}")
}

fn holder_dir() -> &'static str {
    #[cfg(test)]
    if FAIL_HOLDER_DIR.with(|slot| slot.replace(false)) {
        return "/proc/self/fd-missing";
    }
    "/proc/self/fd"
}

fn other_holder(file: &File, pin: &File) -> Result<bool, Stop> {
    let gate = fstat(file).map_err(stop_io)?;
    let own = file.as_raw_fd();
    let pinned = pin.as_raw_fd();
    let entries = fs::read_dir(holder_dir()).map_err(|_| Stop::Bound)?;
    let mut numbers = Vec::new();
    for entry in entries {
        #[cfg(test)]
        if FAIL_HOLDER_ENTRY.with(|slot| slot.replace(false)) {
            return Err(Stop::Bound);
        }
        let name = entry.map_err(|_| Stop::Bound)?.file_name();
        let text = name.to_str().ok_or(Stop::Bound)?;
        numbers.push(text.parse::<i32>().map_err(|_| Stop::Bound)?);
    }
    for number in numbers {
        if number == own || number == pinned {
            continue;
        }
        let Ok(stat) = rustix::fs::stat(format!("/proc/self/fd/{number}")) else {
            continue;
        };
        if stat.st_dev == gate.st_dev && stat.st_ino == gate.st_ino && writable(number)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn store_plan(file: &mut File, plan: &[u8]) -> Result<(), Stop> {
    let len = u64::try_from(plan.len()).map_err(|_| Stop::Bound)?;
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    file.write_all(plan).map_err(|_| Stop::Bound)?;
    file.set_len(len).map_err(|_| Stop::Bound)?;
    Ok(())
}

fn confirmed(file: &mut File, plan: &[u8]) -> Result<(), Stop> {
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut wrote = Vec::new();
    file.read_to_end(&mut wrote).map_err(|_| Stop::Bound)?;
    if wrote.as_slice() == plan {
        Ok(())
    } else {
        Err(Stop::Bound)
    }
}

fn leave_prior(file: &mut File, prior: &[u8]) -> Result<(), Stop> {
    let len = u64::try_from(prior.len()).map_err(|_| Stop::Bound)?;
    if file.seek(SeekFrom::Start(0)).is_err()
        || file.write_all(prior).is_err()
        || file.set_len(len).is_err()
        || confirmed(file, prior).is_err()
    {
        return Err(Stop::Bound);
    }
    Ok(())
}

fn stop_io(err: Errno) -> Stop {
    if err == Errno::LOOP || err == Errno::XDEV {
        Stop::Escape
    } else {
        Stop::Bound
    }
}
