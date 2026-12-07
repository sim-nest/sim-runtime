// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Make this call's own receipt harmless when its name cannot be removed.
//!
//! A failed publication must not become a later zero-work read. Only the
//! inode this call still holds is changed. A different inode is left as it
//! is. A still-matching body is not synced into the directory.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{AtFlags, Mode, OFlags, fstat, openat, statat};
use rustix::io::Errno;

pub(super) fn sync_marker_read(file: &File) -> bool {
    #[cfg(test)]
    {
        super::sync_file(file) && !super::hooks::consume_marker_read_fail()
    }
    #[cfg(not(test))]
    {
        super::sync_file(file)
    }
}

pub(super) enum Spoil {
    Foreign,
    Spoiled,
    Kept,
}

pub(super) fn spoil_same(dir: &File, name: &str, file: &File) -> Spoil {
    match identity(dir, name, file) {
        Identity::Other => return Spoil::Foreign,
        Identity::Unreadable => return Spoil::Kept,
        Identity::Same => {}
    }
    if !truncate_blocked() {
        let _ = file.set_len(0);
    }
    if !harmless(file) {
        overwrite(file);
    }
    if !harmless(file) || !sync_spoiled(file) {
        return Spoil::Kept;
    }
    Spoil::Spoiled
}

pub(super) fn drop_marker(dir: &File, name: &str, file: &File) {
    let gone = !marker_unlink_blocked()
        && super::unlink_if_same(dir, name, file)
        && super::name_absent(dir, name);
    if gone || matches!(spoil_same(dir, name, file), Spoil::Spoiled) {
        let _ = super::sync_directory(dir);
    }
}

enum Identity {
    Same,
    Other,
    Unreadable,
}

fn identity(dir: &File, name: &str, file: &File) -> Identity {
    if seal_stat_blocked(name) {
        return Identity::Unreadable;
    }
    let Ok(opened) = fstat(file) else {
        return Identity::Unreadable;
    };
    match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(named) if opened.st_dev == named.st_dev && opened.st_ino == named.st_ino => {
            Identity::Same
        }
        Ok(_) | Err(Errno::NOENT) => Identity::Other,
        Err(_) => Identity::Unreadable,
    }
}

fn sync_spoiled(file: &File) -> bool {
    if spoil_sync_blocked() {
        return false;
    }
    super::sync_file(file)
}

fn seal_stat_blocked(name: &str) -> bool {
    #[cfg(test)]
    {
        name == "seal" && std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_STAT").is_some()
    }
    #[cfg(not(test))]
    {
        let _ = name;
        false
    }
}

fn spoil_sync_blocked() -> bool {
    #[cfg(test)]
    {
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_SPOIL_SYNC").is_some()
    }
    #[cfg(not(test))]
    false
}

fn overwrite(file: &File) {
    let Ok(mut owned) = file.try_clone() else {
        return;
    };
    if owned.seek(SeekFrom::Start(0)).is_ok() {
        let _ = owned.write_all(b"void\n");
    }
}

fn harmless(file: &File) -> bool {
    let Ok(stat) = fstat(file) else {
        return false;
    };
    if stat.st_size == 0 {
        return true;
    }
    let Ok(mut owned) = file.try_clone() else {
        return false;
    };
    if owned.seek(SeekFrom::Start(0)).is_err() {
        return false;
    }
    let mut buf = [0_u8; 5];
    matches!(owned.read(&mut buf), Ok(5)) && buf == *b"void\n"
}

fn truncate_blocked() -> bool {
    #[cfg(test)]
    {
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_RECEIPT_TRUNCATE").is_some()
    }
    #[cfg(not(test))]
    false
}

fn marker_unlink_blocked() -> bool {
    #[cfg(test)]
    {
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_MARKER_UNLINK").is_some()
    }
    #[cfg(not(test))]
    false
}

pub(super) fn hide_new_marker(dir: &File, lock: &File, name: &str) {
    if matches!(marker_hold(dir, lock), super::LockHold::Replaced) {
        return;
    }
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return;
    };
    let file = File::from(fd);
    if matches!(marker_hold(dir, lock), super::LockHold::Replaced) {
        return;
    }
    drop_marker(dir, name, &file);
}

fn marker_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    if super::hooks::marker_lock_unreadable() {
        return super::LockHold::Unreadable;
    }
    super::lock_hold(dir, lock)
}
