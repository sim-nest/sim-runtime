// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checkout writes that stay on one opened source directory.
//!
//! The directory is opened with `O_DIRECTORY` and `O_NOFOLLOW`. Creates,
//! rewrites, renames, and unlinks then use that file descriptor. Replacing
//! the `src` path afterwards cannot redirect the partial. A hard link is
//! classified before any write open, including when that open would be denied.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{
    AtFlags, FileType, Mode, OFlags, fstat, open, openat, renameat, statat, unlinkat,
};
use rustix::io::Errno;

use super::Stop;

const PARTIAL: &str = ".land-partial";
const TARGET: &str = "a.txt";

pub(super) struct Src {
    fd: OwnedFd,
}

pub(super) fn open_src(root: &Path) -> Result<Src, Stop> {
    let fd = open(
        root.join("src"),
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(stop_io)?;
    Ok(Src { fd })
}

pub(super) fn write_partial(src: &Src, bytes: &[u8]) -> Result<(), Stop> {
    match lookup(src, PARTIAL)? {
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

pub(super) fn rename_partial(src: &Src) -> Result<(), Stop> {
    renameat(&src.fd, PARTIAL, &src.fd, TARGET).map_err(stop_io)
}

enum Node {
    Absent,
    File,
    Link,
    Alias,
}

fn lookup(src: &Src, name: &str) -> Result<Node, Stop> {
    match statat(&src.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(node(&stat)),
        Err(Errno::NOENT) => Ok(Node::Absent),
        Err(err) => Err(stop_io(err)),
    }
}

fn node(stat: &rustix::fs::Stat) -> Node {
    let kind = FileType::from_raw_mode(stat.st_mode);
    if kind.is_symlink() {
        Node::Link
    } else if kind.is_file() && stat.st_nlink == 1 {
        Node::File
    } else {
        Node::Alias
    }
}

fn commit(mut file: File, bytes: &[u8]) -> Result<(), Stop> {
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut prior = Vec::new();
    file.read_to_end(&mut prior).map_err(|_| Stop::Bound)?;
    let stat = fstat(&file).map_err(stop_io)?;
    match node(&stat) {
        Node::File => {}
        Node::Link => return Err(Stop::Escape),
        Node::Absent | Node::Alias => return Err(Stop::Alias),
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
        Node::File => Ok(()),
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
