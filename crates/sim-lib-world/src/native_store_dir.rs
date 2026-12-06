// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Private directory creation for one native install.
//!
//! The writer keeps the directory descriptor it opened. A different inode
//! at the final name is moved aside. A failed parent sync does not leave
//! that substitute at the final name. A swap before the first open is not
//! observed.

use std::fs::File;

use rustix::fs::{
    AtFlags, Mode, OFlags, RenameFlags, fchmod, fstat, mkdirat, openat, renameat_with, statat,
    unlinkat,
};

pub(super) fn mkdir_private(parent: &File, name: &std::ffi::OsStr) -> Option<File> {
    let temp = super::temp_name();
    mkdirat(parent, temp.as_str(), Mode::from_raw_mode(0o700)).ok()?;
    let first = statat(parent, temp.as_str(), AtFlags::SYMLINK_NOFOLLOW).ok()?;
    let fd = match openat(
        parent,
        temp.as_str(),
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(_) => {
            remove_dir_if_same(parent, temp.as_str(), &first);
            return None;
        }
    };
    let file = File::from(fd);
    let opened = fstat(&file).ok()?;
    if opened.st_dev != first.st_dev || opened.st_ino != first.st_ino {
        if same_inode(parent, temp.as_str(), &first) {
            remove_dir_if_same(parent, temp.as_str(), &first);
        } else {
            discard_other(parent, temp.as_str());
        }
        return None;
    }
    if fchmod(&file, Mode::from_raw_mode(0o700)).is_err() {
        remove_dir_if_same(parent, temp.as_str(), &opened);
        return None;
    }
    let created = fstat(&file).ok()?;
    if !same_inode(parent, temp.as_str(), &created) || !super::private_dir(&created) {
        remove_dir_if_same(parent, temp.as_str(), &created);
        return None;
    }
    if !super::sync_file(parent) {
        remove_dir_if_same(parent, temp.as_str(), &created);
        return None;
    }
    if !same_inode(parent, temp.as_str(), &created) || !super::private_dir_file(&file) {
        remove_dir_if_same(parent, temp.as_str(), &created);
        return None;
    }
    #[cfg(test)]
    replace_temp_dir(parent, temp.as_str());
    if !same_inode(parent, temp.as_str(), &created) || !super::private_dir_file(&file) {
        remove_dir_if_same(parent, temp.as_str(), &created);
        return None;
    }
    if renameat_with(parent, temp.as_str(), parent, name, RenameFlags::NOREPLACE).is_err() {
        remove_dir_if_same(parent, temp.as_str(), &created);
        let _ = super::sync_file(parent);
        return None;
    }
    #[cfg(test)]
    note_final_inode(parent, name, &created);
    if !same_inode(parent, name, &created) || !super::private_dir_file(&file) {
        discard_other(parent, name);
        let _ = super::sync_directory(parent);
        return None;
    }
    if !finish_sync(parent, name) {
        if same_inode(parent, name, &created) {
            remove_dir_if_same(parent, name, &created);
        } else {
            discard_other(parent, name);
        }
        let _ = super::sync_file(parent);
        return None;
    }
    if !same_inode(parent, name, &created) || !super::private_dir_file(&file) {
        discard_other(parent, name);
        return None;
    }
    Some(file)
}

fn finish_sync(parent: &File, name: &std::ffi::OsStr) -> bool {
    #[cfg(test)]
    if swap_final_for_test(parent, name) {
        return false;
    }
    #[cfg(not(test))]
    let _ = name;
    super::sync_directory(parent)
}

fn same_inode(
    parent: &File,
    name: impl AsRef<std::ffi::OsStr>,
    created: &rustix::fs::Stat,
) -> bool {
    statat(parent, name.as_ref(), AtFlags::SYMLINK_NOFOLLOW)
        .ok()
        .is_some_and(|stat| stat.st_dev == created.st_dev && stat.st_ino == created.st_ino)
}

fn remove_dir_if_same(
    parent: &File,
    name: impl AsRef<std::ffi::OsStr>,
    created: &rustix::fs::Stat,
) {
    let name = name.as_ref();
    if same_inode(parent, name, created) {
        let _ = unlinkat(parent, name, AtFlags::REMOVEDIR);
    }
}

fn discard_other(parent: &File, name: impl AsRef<std::ffi::OsStr>) {
    let aside = super::temp_name();
    let _ = renameat_with(
        parent,
        name.as_ref(),
        parent,
        aside.as_str(),
        RenameFlags::NOREPLACE,
    );
}

#[cfg(test)]
static PUBLISHED_OTHER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn published_other() -> bool {
    PUBLISHED_OTHER.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
fn note_final_inode(parent: &File, name: &std::ffi::OsStr, created: &rustix::fs::Stat) {
    let Ok(named) = statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return;
    };
    if named.st_dev != created.st_dev || named.st_ino != created.st_ino {
        PUBLISHED_OTHER.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
fn replace_temp_dir(parent: &File, temp: &str) {
    if std::env::var_os("SIM_WORLD_NATIVE_REPLACE_MKDIR").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let aside = super::temp_name();
    if renameat_with(parent, temp, parent, aside.as_str(), RenameFlags::NOREPLACE).is_err() {
        return;
    }
    let _ = mkdirat(parent, temp, Mode::from_raw_mode(0o700));
}

#[cfg(test)]
fn swap_final_for_test(parent: &File, name: &std::ffi::OsStr) -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_SWAP_FINAL").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    let aside = super::temp_name();
    if renameat_with(parent, name, parent, aside.as_str(), RenameFlags::NOREPLACE).is_err() {
        return false;
    }
    mkdirat(parent, name, Mode::from_raw_mode(0o700)).is_ok()
}
