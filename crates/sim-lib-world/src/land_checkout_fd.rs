// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checkout writes that stay on one opened source directory.
//!
//! The directory is opened with `O_DIRECTORY` and `O_NOFOLLOW`. Creates,
//! rewrites, renames, and unlinks then use that file descriptor. A hard
//! link is classified before its bytes are read. Bytes already stored on
//! the opened partial are checked before truncation. Rename and unlink of
//! a written partial proceed only when the directory entry still names
//! that inode.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, flock, fstat, open, openat, renameat, statat,
    unlinkat,
};
use rustix::io::Errno;

use super::Stop;

const PARTIAL: &str = ".land-partial";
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

pub(super) fn unlink_partial(src: &Src) -> Result<(), Stop> {
    match unlinkat(&src.fd, PARTIAL, AtFlags::empty()) {
        Ok(()) => Ok(()),
        Err(Errno::NOENT) => Ok(()),
        Err(err) => Err(stop_io(err)),
    }
}

pub(super) fn unlink_written(src: &Src, written: &Written) -> Result<(), Stop> {
    ensure_same(src, written)?;
    unlink_partial(src)
}

pub(super) fn rename_partial(src: &Src, written: &Written) -> Result<(), Stop> {
    ensure_same(src, written)?;
    renameat(&src.fd, PARTIAL, &src.fd, TARGET).map_err(stop_io)?;
    let named = statat(&src.fd, TARGET, AtFlags::SYMLINK_NOFOLLOW).map_err(stop_io)?;
    let live = fstat(&written.file).map_err(stop_io)?;
    if named.st_dev != live.st_dev || named.st_ino != live.st_ino {
        return Err(Stop::Bound);
    }
    match node(&named) {
        Node::File => Ok(()),
        Node::Link => Err(Stop::Escape),
        Node::Absent | Node::Alias => Err(Stop::Alias),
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
    let fd = openat(
        &src.fd,
        PARTIAL,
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
