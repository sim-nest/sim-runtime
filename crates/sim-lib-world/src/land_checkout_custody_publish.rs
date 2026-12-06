// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Publishes one checkout file from an inode that has no name while the
//! bytes are written.
//!
//! `st_nlink` is zero for that write, so another process cannot open the
//! inode and a pause cannot change those bytes. This kernel has no call
//! that replaces an existing directory entry with an unnamed inode.
//! `linkat` then `renameat` gives the inode the name `a.txt`. The name
//! from `linkat` is visible to the caller uid until `renameat`, and a
//! descriptor opened then can write the inode after the rename. A lease
//! is not that fence. This is not a directory lease and does not close a
//! directory rename.
//!
//! The admitted mode is set with `fchmod` after the bytes are written
//! and before the inode is linked. A write can clear a set-user-ID bit,
//! so the mode is applied to the finished bytes. If the admitted
//! descriptor's bytes change before `linkat`, this returns custody and
//! creates no name. After a name exists, a failure is bound, including
//! a symlink at the published name. That name is not removed by a later
//! lookup, and the admitted bytes are not published over `a.txt` again.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use rustix::fs::{AtFlags, FileType, Mode, fchmod, fstat, linkat, renameat, statat};

use super::super::Stop;

pub(super) fn install(
    src: &super::super::fd::Src,
    bytes: &[u8],
    admitted: &mut File,
    admitted_bytes: &[u8],
    root: &Path,
) -> Result<Vec<u8>, Stop> {
    let mode = admitted_mode(admitted)?;
    let mut file = super::super::fd::exclusive_inode(src)?;
    if file.write_all(bytes).is_err() || fchmod(&file, mode).is_err() {
        return Err(Stop::Custody);
    }
    if !still_exclusive(&mut file, bytes, mode)? {
        return Err(Stop::Custody);
    }
    // A pause here can change the admitted inode. It cannot open this
    // inode, which still has no directory entry.
    super::super::fd::fire(root, super::super::fd::Interval::BeforePublish);
    if !still_exclusive(&mut file, bytes, mode)? || admitted_changed(admitted, admitted_bytes)? {
        return Err(Stop::Custody);
    }
    let dir = super::super::fd::src_directory(src);
    let stat = match fstat(&file) {
        Ok(stat) => stat,
        Err(_) => return Err(Stop::Custody),
    };
    let name = format!(".land-{}", stat.st_ino);
    if linkat(&file, "", dir, &name, AtFlags::EMPTY_PATH).is_err() {
        return Err(Stop::Custody);
    }
    // A directory entry exists. Later failures are bound. Do not unlink
    // `name`: resolving it again can remove a different entry.
    if renameat(dir, &name, dir, super::super::fd::TARGET).is_err() {
        return Err(Stop::Bound);
    }
    super::super::fd::fire(root, super::super::fd::Interval::AfterPublish);
    let named = match statat(dir, super::super::fd::TARGET, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(_) => return Err(Stop::Bound),
    };
    // The name exists. A symlink here is bound, not an escape.
    if FileType::from_raw_mode(named.st_mode).is_symlink() {
        return Err(Stop::Bound);
    }
    if named.st_dev != stat.st_dev
        || named.st_ino != stat.st_ino
        || named.st_nlink != 1
        || Mode::from_raw_mode(named.st_mode) != mode
        || !same_bytes(&mut file, bytes)?
    {
        return Err(Stop::Bound);
    }
    Ok(bytes.to_vec())
}

fn admitted_mode(file: &File) -> Result<Mode, Stop> {
    let stat = fstat(file).map_err(|_| Stop::Custody)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(Stop::Custody);
    }
    Ok(Mode::from_raw_mode(stat.st_mode))
}

fn admitted_changed(file: &mut File, admitted: &[u8]) -> Result<bool, Stop> {
    Ok(read_fd(file, Stop::Custody)? != admitted)
}

fn still_exclusive(file: &mut File, bytes: &[u8], mode: Mode) -> Result<bool, Stop> {
    let stat = fstat(&*file).map_err(|_| Stop::Custody)?;
    if stat.st_nlink != 0
        || !FileType::from_raw_mode(stat.st_mode).is_file()
        || Mode::from_raw_mode(stat.st_mode) != mode
    {
        return Ok(false);
    }
    Ok(read_fd(file, Stop::Custody)? == bytes)
}

fn same_bytes(file: &mut File, bytes: &[u8]) -> Result<bool, Stop> {
    let stat = fstat(&*file).map_err(|_| Stop::Bound)?;
    if stat.st_nlink != 1 || !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Ok(false);
    }
    Ok(read_fd(file, Stop::Bound)? == bytes)
}

fn read_fd(file: &mut File, stop: Stop) -> Result<Vec<u8>, Stop> {
    if file.seek(SeekFrom::Start(0)).is_err() {
        return Err(stop);
    }
    let mut got = Vec::new();
    file.read_to_end(&mut got).map_err(|_| stop)?;
    Ok(got)
}
