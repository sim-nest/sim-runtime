// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checkout writes that stay on one opened source directory.
//!
//! The directory is opened with `O_DIRECTORY` and `O_NOFOLLOW`. Operation
//! owned scratch is an unnamed inode. Its retirement is the close of the
//! descriptor this operation holds. An existing directory name stays,
//! including a private replacement. Publication links a held inode onto an
//! absent target, or renames a name this operation just created onto
//! `a.txt`. A failed publication leaves the destination name.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::path::Path;

use rustix::fs::{AtFlags, FileType, Mode, OFlags, fstat, linkat, open, openat, renameat, statat};
use rustix::io::Errno;

use super::Stop;

const PARTIAL: &str = ".land-partial";
const PUBLISH: &str = ".land-publish";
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
            let (bytes, again) = read_at(src, PARTIAL)?;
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

pub(super) fn publish(src: &Src, written: &Written, bytes: &[u8]) -> Result<(), Stop> {
    let live = fstat(&written.file).map_err(stop_io)?;
    if live.st_dev != written.dev || live.st_ino != written.ino {
        return Err(Stop::Bound);
    }
    let held = unnamed(src, bytes)?;
    if let Err(stop) = pin(src, &held, PUBLISH)
        && !matches!(stop, Stop::Bound)
    {
        return Err(stop);
    }
    install(src, &held)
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

pub(super) fn install(src: &Src, held: &File) -> Result<(), Stop> {
    let stat = fstat(held).map_err(stop_io)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() || stat.st_nlink > 1 {
        return Err(Stop::Bound);
    }
    if same_file(src, TARGET, held)? {
        return Ok(());
    }
    if same_file(src, PUBLISH, held)? {
        renameat(&src.fd, PUBLISH, &src.fd, TARGET).map_err(stop_io)?;
        return target_holds(src, held);
    }
    match statat(&src.fd, TARGET, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => {
            pin(src, held, TARGET)?;
            target_holds(src, held)
        }
        Ok(_) => {
            let name = place_held(src, held)?;
            renameat(&src.fd, name.as_str(), &src.fd, TARGET).map_err(stop_io)?;
            target_holds(src, held)
        }
        Err(err) => Err(stop_io(err)),
    }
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

fn target_holds(src: &Src, held: &File) -> Result<(), Stop> {
    if same_file(src, TARGET, held)? {
        let live = fstat(held).map_err(stop_io)?;
        if FileType::from_raw_mode(live.st_mode).is_file() {
            return Ok(());
        }
    }
    Err(Stop::Bound)
}

fn place_held(src: &Src, prior: &File) -> Result<String, Stop> {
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

fn name_exists(src: &Src, name: &str) -> Result<bool, Stop> {
    match statat(&src.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => Ok(true),
        Err(Errno::NOENT) => Ok(false),
        Err(err) => Err(stop_io(err)),
    }
}

fn stop_io(err: Errno) -> Stop {
    if err == Errno::LOOP {
        Stop::Escape
    } else {
        Stop::Bound
    }
}
