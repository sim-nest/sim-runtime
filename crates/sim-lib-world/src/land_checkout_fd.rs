// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checkout writes that stay on one opened source directory.
//!
//! The directory is opened with `O_DIRECTORY` and `O_NOFOLLOW`. Creates,
//! rewrites, renames, and unlinks then use that file descriptor. A hard
//! link is classified before its bytes are read. Bytes already stored on
//! the opened partial are checked before truncation. Publication installs
//! the held bytes. An inode with another link is not renamed onto
//! `a.txt`. An interrupt reads the moved partial again before removing
//! it, and a private replacement is left in place.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, RenameFlags, flock, fstat, linkat, open,
    openat, renameat, renameat_with, statat, unlinkat,
};
use rustix::io::Errno;

use super::Stop;

const PARTIAL: &str = ".land-partial";
const PUBLISH: &str = ".land-publish";
const DROP: &str = ".land-drop";
const TARGET: &str = "a.txt";

pub(super) struct Src {
    fd: OwnedFd,
}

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
            let (bytes, again) = read_partial(src)?;
            match classify(&again) {
                Kind::File => Ok(Class::File(bytes)),
                Kind::Link => Ok(Class::Link),
                Kind::Alias => Ok(Class::Alias(identity(&again))),
                Kind::Other => Err(Stop::Bound),
            }
        }
    }
}

pub(super) fn write_partial(src: &Src, bytes: &[u8]) -> Result<Written, Stop> {
    match lookup(src)? {
        Node::Absent => {
            let fd = openat(
                &src.fd,
                PARTIAL,
                OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_raw_mode(0o644),
            )
            .map_err(stop_io)?;
            commit(File::from(fd), bytes)
        }
        Node::File => {
            let fd = openat(
                &src.fd,
                PARTIAL,
                OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(stop_io)?;
            commit(File::from(fd), bytes)
        }
        Node::Link => Err(Stop::Escape),
        Node::Alias => Err(Stop::Alias),
    }
}

fn unlink_name(src: &Src, name: &str) -> Result<(), Stop> {
    match unlinkat(&src.fd, name, AtFlags::empty()) {
        Ok(()) => Ok(()),
        Err(Errno::NOENT) => Ok(()),
        Err(err) => Err(stop_io(err)),
    }
}

pub(super) fn unlink_written(src: &Src, written: &Written) -> Result<(), Stop> {
    ensure_same(src, written)?;
    release_admitted(
        src,
        Some(Gate {
            dev: written.dev,
            ino: written.ino,
        }),
    )
}

pub(super) struct Gate {
    dev: u64,
    ino: u64,
}

pub(super) fn admit_partial(src: &Src) -> Result<Option<Gate>, Stop> {
    classify_partial(src)
}

pub(super) fn unlink_checked(src: &Src) -> Result<(), Stop> {
    release_admitted(src, admit_partial(src)?)
}

pub(super) fn release_admitted(src: &Src, gate: Option<Gate>) -> Result<(), Stop> {
    let Some(gate) = gate else {
        return Ok(());
    };
    let Some(current) = classify_partial(src)? else {
        return Ok(());
    };
    if current.dev != gate.dev || current.ino != gate.ino {
        return Err(Stop::Bound);
    }
    match stage_drop(src)? {
        Some(seen) => commit_drop(src, seen),
        None => Ok(()),
    }
}

pub(super) fn stage_drop(src: &Src) -> Result<Option<Gate>, Stop> {
    let Some(gate) = classify_partial(src)? else {
        return Ok(None);
    };
    if name_exists(src, DROP)? {
        return Err(Stop::Bound);
    }
    match renameat(&src.fd, PARTIAL, &src.fd, DROP) {
        Ok(()) => {}
        Err(Errno::NOENT) => return Ok(None),
        Err(err) => return Err(stop_io(err)),
    }
    let (bytes, stat) = read_at(src, DROP)?;
    if super::private_bytes(&bytes) || stat.st_dev != gate.dev || stat.st_ino != gate.ino {
        put_back(src)?;
        return Err(Stop::Leak);
    }
    if !matches!(classify(&stat), Kind::File) {
        put_back(src)?;
        return Err(Stop::Alias);
    }
    Ok(Some(Gate {
        dev: stat.st_dev,
        ino: stat.st_ino,
    }))
}

pub(super) fn commit_drop(src: &Src, gate: Gate) -> Result<(), Stop> {
    let (bytes, stat) = read_at(src, DROP)?;
    if super::private_bytes(&bytes) || stat.st_dev != gate.dev || stat.st_ino != gate.ino {
        put_back(src)?;
        return Err(Stop::Leak);
    }
    if !matches!(classify(&stat), Kind::File) {
        put_back(src)?;
        return Err(Stop::Alias);
    }
    unlink_name(src, DROP)
}

pub(super) fn publish(
    src: &Src,
    written: &Written,
    bytes: &[u8],
    original: &[u8],
) -> Result<(), Stop> {
    let held = unnamed(src, bytes)?;
    match pin(src, &held, PUBLISH) {
        Ok(()) => {}
        Err(Stop::Bound) if same_file(src, PUBLISH, &held)? => {}
        Err(stop) => return Err(stop),
    }
    if !same_file(src, PUBLISH, &held)? {
        return Err(Stop::Bound);
    }
    install(src, &held, original)?;
    unlink_if_same(src, PARTIAL, written.dev, written.ino);
    Ok(())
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

pub(super) fn pin(src: &Src, file: &File, name: &str) -> Result<(), Stop> {
    linkat(file, "", &src.fd, name, AtFlags::EMPTY_PATH).map_err(stop_io)
}

pub(super) fn install(src: &Src, held: &File, original: &[u8]) -> Result<(), Stop> {
    let stat = fstat(held).map_err(stop_io)?;
    if stat.st_nlink > 1 {
        return Err(Stop::Bound);
    }
    renameat(&src.fd, PUBLISH, &src.fd, TARGET).map_err(stop_io)?;
    if published(src, held)? {
        return Ok(());
    }
    if same_file(src, TARGET, held)? {
        return restore_original(src, original);
    }
    if unlink_name(src, TARGET).is_err() {
        return restore_original(src, original);
    }
    let live = fstat(held).map_err(stop_io)?;
    if live.st_nlink > 1 || !FileType::from_raw_mode(live.st_mode).is_file() {
        return restore_original(src, original);
    }
    match linkat(held, "", &src.fd, TARGET, AtFlags::EMPTY_PATH) {
        Ok(()) if same_file(src, TARGET, held)? => Ok(()),
        _ => restore_original(src, original),
    }
}

enum Kind {
    File,
    Link,
    Alias,
    Other,
}

enum Node {
    Absent,
    File,
    Link,
    Alias,
}

fn lookup(src: &Src) -> Result<Node, Stop> {
    match statat(&src.fd, PARTIAL, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(node(&stat)),
        Err(Errno::NOENT) => Ok(Node::Absent),
        Err(err) => Err(stop_io(err)),
    }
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

fn node(stat: &rustix::fs::Stat) -> Node {
    match classify(stat) {
        Kind::Link => Node::Link,
        Kind::File => Node::File,
        Kind::Alias | Kind::Other => Node::Alias,
    }
}

fn identity(stat: &rustix::fs::Stat) -> Identity {
    Identity {
        dev: stat.st_dev,
        ino: stat.st_ino,
    }
}

fn read_partial(src: &Src) -> Result<(Vec<u8>, rustix::fs::Stat), Stop> {
    read_at(src, PARTIAL)
}

fn read_at(src: &Src, name: &str) -> Result<(Vec<u8>, rustix::fs::Stat), Stop> {
    let fd = openat(
        &src.fd,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(stop_io)?;
    let mut file = File::from(fd);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let stat = fstat(&file).map_err(stop_io)?;
    Ok((bytes, stat))
}

fn commit(mut file: File, bytes: &[u8]) -> Result<Written, Stop> {
    flock(&file, FlockOperation::LockExclusive).map_err(stop_io)?;
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut prior = Vec::new();
    file.read_to_end(&mut prior).map_err(|_| Stop::Bound)?;
    let stat = fstat(&file).map_err(stop_io)?;
    match node(&stat) {
        Node::File => {}
        Node::Link => return Err(Stop::Escape),
        Node::Absent | Node::Alias => return Err(Stop::Alias),
    }
    if super::private_bytes(&prior) {
        return Err(Stop::Leak);
    }
    // Truncation leaves the offset at the old end. Seek before the plan bytes.
    file.set_len(0).map_err(|_| Stop::Bound)?;
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    if file.write_all(bytes).is_err() {
        restore(&mut file, &prior);
        return Err(Stop::Bound);
    }
    let again = fstat(&file).map_err(|err| {
        restore(&mut file, &prior);
        stop_io(err)
    })?;
    match node(&again) {
        Node::File => Ok(Written {
            file,
            dev: again.st_dev,
            ino: again.st_ino,
        }),
        Node::Link => {
            restore(&mut file, &prior);
            Err(Stop::Escape)
        }
        Node::Absent | Node::Alias => {
            restore(&mut file, &prior);
            Err(Stop::Alias)
        }
    }
}

fn same_file(src: &Src, name: &str, file: &File) -> Result<bool, Stop> {
    match statat(&src.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(named) => {
            let live = fstat(file).map_err(stop_io)?;
            Ok(named.st_dev == live.st_dev && named.st_ino == live.st_ino)
        }
        Err(Errno::NOENT) => Ok(false),
        Err(err) => Err(stop_io(err)),
    }
}

fn regular_one(file: &File) -> Result<bool, Stop> {
    let stat = fstat(file).map_err(stop_io)?;
    Ok(matches!(classify(&stat), Kind::File))
}

fn unlink_if_same(src: &Src, _name: &str, dev: u64, ino: u64) {
    let _ = release_admitted(src, Some(Gate { dev, ino }));
}

fn restore_original(src: &Src, original: &[u8]) -> Result<(), Stop> {
    let prior = unnamed(src, original)?;
    let name = place_restore(src, &prior)?;
    renameat(&src.fd, name.as_str(), &src.fd, TARGET).map_err(stop_io)?;
    if !same_file(src, TARGET, &prior)? && unlink_name(src, TARGET).is_ok() {
        let _ = pin(src, &prior, TARGET);
    }
    Err(Stop::Bound)
}

fn published(src: &Src, held: &File) -> Result<bool, Stop> {
    Ok(same_file(src, TARGET, held)? && regular_one(held)?)
}

fn classify_partial(src: &Src) -> Result<Option<Gate>, Stop> {
    match lookup(src)? {
        Node::Absent => Ok(None),
        Node::Link => Err(Stop::Escape),
        Node::Alias => Err(Stop::Alias),
        Node::File => {
            let (bytes, stat) = read_partial(src)?;
            if super::private_bytes(&bytes) {
                return Err(Stop::Leak);
            }
            match classify(&stat) {
                Kind::File => Ok(Some(Gate {
                    dev: stat.st_dev,
                    ino: stat.st_ino,
                })),
                Kind::Link => Err(Stop::Escape),
                Kind::Alias => Err(Stop::Alias),
                Kind::Other => Err(Stop::Bound),
            }
        }
    }
}

fn place_restore(src: &Src, prior: &File) -> Result<String, Stop> {
    for index in 0..16 {
        let name = format!(".land-n{index}");
        if name_exists(src, &name)? {
            continue;
        }
        match pin(src, prior, &name) {
            Ok(()) => return Ok(name),
            Err(Stop::Bound) if name_exists(src, &name)? => continue,
            Err(stop) => return Err(stop),
        }
    }
    Err(Stop::Bound)
}

fn put_back(src: &Src) -> Result<(), Stop> {
    match renameat_with(&src.fd, DROP, &src.fd, PARTIAL, RenameFlags::NOREPLACE) {
        Ok(()) | Err(Errno::EXIST) | Err(Errno::NOENT) => Ok(()),
        Err(err) => Err(stop_io(err)),
    }
}

fn name_exists(src: &Src, name: &str) -> Result<bool, Stop> {
    match statat(&src.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(err) => Err(stop_io(err)),
    }
}

fn ensure_same(src: &Src, written: &Written) -> Result<(), Stop> {
    let named = statat(&src.fd, PARTIAL, AtFlags::SYMLINK_NOFOLLOW).map_err(stop_io)?;
    let live = fstat(&written.file).map_err(stop_io)?;
    if named.st_dev != live.st_dev
        || named.st_ino != live.st_ino
        || named.st_dev != written.dev
        || named.st_ino != written.ino
    {
        return Err(Stop::Bound);
    }
    match node(&named) {
        Node::File => Ok(()),
        Node::Link => Err(Stop::Escape),
        Node::Absent | Node::Alias => Err(Stop::Alias),
    }
}

fn restore(file: &mut File, prior: &[u8]) {
    if file.seek(SeekFrom::Start(0)).is_ok() {
        let _ = file.set_len(0);
        let _ = file.seek(SeekFrom::Start(0));
        let _ = file.write_all(prior);
    }
}

fn stop_io(err: Errno) -> Stop {
    if err == Errno::LOOP {
        Stop::Escape
    } else {
        Stop::Bound
    }
}
