// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Publishes one checkout file by renaming an unnamed inode onto `a.txt`.
//!
//! The bytes are written only while `st_nlink` is zero. That inode has no
//! directory entry, so another process cannot open it, and a pause after
//! the lease check cannot add a writer to it. The observed inode is not
//! written and is not truncated. `linkat` then gives the finished inode one
//! temporary name, and `renameat` installs that name over `a.txt`. The
//! temporary name is not a hold against the caller uid. This is not a
//! directory lease and does not close a directory rename.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use rustix::fs::{AtFlags, FileType, fstat, linkat, renameat, statat, unlinkat};

use super::super::Stop;

pub(super) fn install(
    src: &super::super::fd::Src,
    bytes: &[u8],
    root: &Path,
) -> Result<Vec<u8>, Stop> {
    let mut file = super::super::fd::exclusive_inode(src)?;
    if file.write_all(bytes).is_err() {
        return Err(Stop::Custody);
    }
    if !exclusive_bytes(&mut file, bytes)? {
        return Err(Stop::Custody);
    }
    // The lease check has already returned. A pause here can let another
    // writer change the observed inode. This inode stays unnamed until the
    // link below, so that writer cannot change these bytes.
    super::super::fd::fire(root, super::super::fd::Interval::BeforePublish);
    if !exclusive_bytes(&mut file, bytes)? {
        return Err(Stop::Custody);
    }
    let dir = super::super::fd::src_directory(src);
    let stat = fstat(&file).map_err(|_| Stop::Bound)?;
    let name = format!(".land-{}", stat.st_ino);
    if linkat(&file, "", dir, &name, AtFlags::EMPTY_PATH).is_err() {
        return Err(Stop::Custody);
    }
    if renameat(dir, &name, dir, super::super::fd::TARGET).is_err() {
        return match unlinkat(dir, &name, AtFlags::empty()) {
            Ok(()) => Err(Stop::Custody),
            Err(_) => Err(Stop::Bound),
        };
    }
    let named = match statat(dir, super::super::fd::TARGET, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(_) => return Err(Stop::Bound),
    };
    if FileType::from_raw_mode(named.st_mode).is_symlink() {
        return Err(Stop::Escape);
    }
    if named.st_dev != stat.st_dev || named.st_ino != stat.st_ino || named.st_nlink != 1 {
        return Err(Stop::Bound);
    }
    let installed = super::super::fd::read_name(src, super::super::fd::TARGET)?;
    if installed == bytes {
        Ok(installed)
    } else {
        Err(Stop::Bound)
    }
}

fn exclusive_bytes(file: &mut File, bytes: &[u8]) -> Result<bool, Stop> {
    let stat = fstat(&*file).map_err(|_| Stop::Bound)?;
    if stat.st_nlink != 0 || !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut got = Vec::new();
    file.read_to_end(&mut got).map_err(|_| Stop::Bound)?;
    Ok(got == bytes)
}
