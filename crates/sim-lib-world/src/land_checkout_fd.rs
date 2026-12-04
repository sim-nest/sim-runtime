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
//! unnamed inode through a descriptor for the observed target inode. An
//! inode that already has a directory link is not published. A failed
//! publication leaves the destination bytes.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

#[cfg(test)]
use rustix::fs::linkat;
use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, flock, fstat, open, openat, statat,
};
use rustix::io::Errno;

use super::Stop;

const PARTIAL: &str = ".land-partial";
const TARGET: &str = "a.txt";

pub(super) struct Src {
    fd: OwnedFd,
}

#[derive(Clone, Copy)]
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

pub(super) fn read_target(src: &Src) -> Result<(Vec<u8>, Identity), Stop> {
    let (mut file, stat) = open_target(src)?;
    if !matches!(classify(&stat), Kind::File) {
        return Err(kind_stop(&stat));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let again = fstat(&file).map_err(stop_io)?;
    if !matches!(classify(&again), Kind::File) {
        return Err(kind_stop(&again));
    }
    Ok((bytes, identity(&again)))
}

#[cfg(test)]
pub(super) fn target_gate(src: &Src) -> Result<Identity, Stop> {
    let stat = statat(&src.fd, TARGET, AtFlags::SYMLINK_NOFOLLOW).map_err(stop_io)?;
    if !matches!(classify(&stat), Kind::File) {
        return Err(kind_stop(&stat));
    }
    Ok(identity(&stat))
}

pub(super) fn read_nofollow(path: &Path) -> Result<Option<Vec<u8>>, Stop> {
    match open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Err(Errno::NOENT) => Ok(None),
        Err(err) => Err(stop_io(err)),
        Ok(fd) => {
            let mut file = File::from(fd);
            let stat = fstat(&file).map_err(stop_io)?;
            if !FileType::from_raw_mode(stat.st_mode).is_file() {
                return Err(Stop::Bound);
            }
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
            Ok(Some(bytes))
        }
    }
}

pub(super) fn publish(
    src: &Src,
    written: &Written,
    gate: &Identity,
    original: &[u8],
) -> Result<(), Stop> {
    let live = fstat(&written.file).map_err(stop_io)?;
    if live.st_dev != written.dev || live.st_ino != written.ino {
        return Err(Stop::Bound);
    }
    install(src, &written.file, gate, original)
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
    gate: &Identity,
    original: &[u8],
) -> Result<(), Stop> {
    let plan = held_plan(held)?;
    write_observed(src, gate, original, &plan)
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

fn kind_stop(stat: &rustix::fs::Stat) -> Stop {
    match classify(stat) {
        Kind::Link => Stop::Escape,
        Kind::Alias => Stop::Alias,
        Kind::File | Kind::Other => Stop::Bound,
    }
}

fn read_fd(src: &Src, name: &str) -> Result<(Vec<u8>, rustix::fs::Stat), Stop> {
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

fn open_target(src: &Src) -> Result<(File, rustix::fs::Stat), Stop> {
    let fd = openat(
        &src.fd,
        TARGET,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(stop_io)?;
    let file = File::from(fd);
    let stat = fstat(&file).map_err(stop_io)?;
    Ok((file, stat))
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

fn write_observed(src: &Src, gate: &Identity, original: &[u8], plan: &[u8]) -> Result<(), Stop> {
    let fd = openat(
        &src.fd,
        TARGET,
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(stop_io)?;
    let mut file = File::from(fd);
    flock(&file, FlockOperation::LockExclusive).map_err(stop_io)?;
    let stat = fstat(&file).map_err(stop_io)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(Stop::Bound);
    }
    if stat.st_nlink != 1 {
        return Err(Stop::Alias);
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let same = stat.st_dev == gate.dev && stat.st_ino == gate.ino;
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
    if file.seek(SeekFrom::Start(0)).is_err()
        || file.set_len(0).is_err()
        || file.seek(SeekFrom::Start(0)).is_err()
        || file.write_all(plan).is_err()
    {
        restore(&mut file, &bytes);
        return Err(Stop::Bound);
    }
    let after = match fstat(&file) {
        Ok(stat) => stat,
        Err(err) => {
            restore(&mut file, &bytes);
            return Err(stop_io(err));
        }
    };
    if after.st_dev != gate.dev || after.st_ino != gate.ino || after.st_nlink != 1 {
        restore(&mut file, &bytes);
        return Err(Stop::Bound);
    }
    Ok(())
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
