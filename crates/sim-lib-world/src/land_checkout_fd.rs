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
//! stops the write. An identity lookup that fails for a reason other than a
//! missing descriptor number also stops the write. A missing number is
//! closed. A directory name that no longer refers to that descriptor is
//! classified and left in place, including when the old inode still has one
//! link under another name. Classification stats the name before opening it.
//! An inode
//! that already has a directory link is not published. A link count of zero
//! after the write classifies the name that stands there and leaves it in
//! place. A hard link discovered before or after the write is restored and
//! reported as an alias. A failed
//! or partial publication restores the prior bytes and reads them back before
//! it returns. A stat failure after the write returns that restore result.
//! Reads beneath the worktree reject a symlink at every component.

#[cfg(test)]
use std::cell::Cell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;

#[cfg(test)]
use rustix::fs::linkat;
use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, ResolveFlags, flock, fstat, open, openat,
    openat2, statat,
};
use rustix::io::Errno;

use super::Stop;

#[path = "land_checkout_scan.rs"]
mod scan;

#[cfg(test)]
pub(super) use scan::{
    arm_fdinfo_failure, arm_holder_dir_failure, arm_holder_entry_failure, arm_holder_stat_failure,
};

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

/// Classifies `a.txt` before opening it. A hard link returns [`Target::Alias`]
/// with no byte scan. A non-file returns bound without an open. A regular
/// file is opened with `O_NONBLOCK` and keeps its descriptor.
pub(super) fn class_target(src: &Src) -> Result<Target, Stop> {
    let stat = stat_target(src)?;
    match classify(&stat) {
        Kind::Link => return Err(Stop::Escape),
        Kind::Other => return Err(Stop::Bound),
        Kind::Alias => return Ok(Target::Alias(identity(&stat))),
        Kind::File => {}
    }
    let (mut file, opened) = open_target(src, OFlags::RDONLY)?;
    if opened.st_dev != stat.st_dev || opened.st_ino != stat.st_ino {
        return Err(Stop::Bound);
    }
    match classify(&opened) {
        Kind::Link => return Err(Stop::Escape),
        Kind::Other => return Err(Stop::Bound),
        Kind::Alias => return Ok(Target::Alias(identity(&opened))),
        Kind::File => {}
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let again = fstat(&file).map_err(stop_io)?;
    if again.st_dev != opened.st_dev || again.st_ino != opened.st_ino {
        return Err(Stop::Bound);
    }
    match classify(&again) {
        Kind::File => Ok(Target::File { bytes, pin: file }),
        Kind::Alias => Ok(Target::Alias(identity(&again))),
        Kind::Link => Err(Stop::Escape),
        Kind::Other => Err(Stop::Bound),
    }
}

#[cfg(test)]
pub(super) fn target_gate(src: &Src) -> Result<File, Stop> {
    let stat = stat_target(src)?;
    if !matches!(classify(&stat), Kind::File) {
        return Err(kind_stop(&stat));
    }
    let (file, opened) = open_target(src, OFlags::RDONLY)?;
    if opened.st_dev != stat.st_dev
        || opened.st_ino != stat.st_ino
        || !matches!(classify(&opened), Kind::File)
    {
        return Err(Stop::Bound);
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
    let stat = stat_named(&src.fd, name)?;
    match classify(&stat) {
        Kind::Link => return Err(Stop::Escape),
        Kind::Alias => return Err(Stop::Alias),
        Kind::Other => return Err(Stop::Bound),
        Kind::File => {}
    }
    let mut file = open_named(&src.fd, name, OFlags::RDONLY | OFlags::NONBLOCK)?;
    let opened = fstat(&file).map_err(stop_io)?;
    if opened.st_dev != stat.st_dev || opened.st_ino != stat.st_ino {
        return Err(Stop::Bound);
    }
    match classify(&opened) {
        Kind::Link => return Err(Stop::Escape),
        Kind::Alias => return Err(Stop::Alias),
        Kind::Other => return Err(Stop::Bound),
        Kind::File => {}
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let again = fstat(&file).map_err(stop_io)?;
    if again.st_dev != opened.st_dev || again.st_ino != opened.st_ino {
        return Err(Stop::Bound);
    }
    match classify(&again) {
        Kind::File => Ok(bytes),
        Kind::Alias => Err(Stop::Alias),
        Kind::Link => Err(Stop::Escape),
        Kind::Other => Err(Stop::Bound),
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

fn stat_target(src: &Src) -> Result<rustix::fs::Stat, Stop> {
    stat_named(&src.fd, TARGET)
}

fn stat_named(dir: &OwnedFd, name: &str) -> Result<rustix::fs::Stat, Stop> {
    if !relative_parts(name) {
        return Err(Stop::Escape);
    }
    statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).map_err(stop_io)
}

fn open_target(src: &Src, flags: OFlags) -> Result<(File, rustix::fs::Stat), Stop> {
    let file = open_named(&src.fd, TARGET, flags | OFlags::NONBLOCK)?;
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
}

#[cfg(test)]
pub(super) fn arm_interval(when: Interval, hook: fn(&Path)) {
    INTERVAL.with(|slot| slot.set(Some((when, hook))));
}

#[cfg(test)]
pub(super) fn clear_interval() {
    INTERVAL.with(|slot| slot.set(None));
    FAIL_AFTER_FSTAT.with(|slot| slot.set(false));
    scan::clear_failures();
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
    decide_or_classify(src, &mut file, &gate, original)?;
    fire(root, Interval::BeforeStore);
    let decision = decide_or_classify(src, &mut file, &gate, original)?;
    fire(root, Interval::AfterRead);
    if scan::other_holder(&file, pin)? {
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
    if !entry_names(src, &file)? || after.st_nlink == 0 {
        leave_prior(&mut file, &decision)?;
        return Err(match classify_unlinked(src) {
            Err(stop) => stop,
            Ok(_) => Stop::Bound,
        });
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

fn decide_or_classify(
    src: &Src,
    file: &mut File,
    gate: &rustix::fs::Stat,
    original: &[u8],
) -> Result<Vec<u8>, Stop> {
    if !entry_names(src, file)? {
        return classify_unlinked(src);
    }
    match decide_target(file, gate, original) {
        Err(Stop::Unlinked) => classify_unlinked(src),
        other => other,
    }
}

fn entry_names(src: &Src, file: &File) -> Result<bool, Stop> {
    let live = fstat(file).map_err(stop_io)?;
    match statat(&src.fd, TARGET, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(named) => Ok(named.st_dev == live.st_dev && named.st_ino == live.st_ino),
        Err(Errno::NOENT) => Ok(false),
        Err(err) => Err(stop_io(err)),
    }
}

fn classify_unlinked(src: &Src) -> Result<Vec<u8>, Stop> {
    match class_target(src) {
        Ok(Target::File { bytes, .. }) if super::private_bytes(&bytes) => Err(Stop::Leak),
        Ok(Target::File { .. }) => Err(Stop::Bound),
        Ok(Target::Alias(_)) => Err(Stop::Alias),
        Err(stop) => Err(stop),
    }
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
    if stat.st_nlink == 0 {
        return Err(Stop::Unlinked);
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
    if again.st_nlink == 0 {
        return Err(Stop::Unlinked);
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
