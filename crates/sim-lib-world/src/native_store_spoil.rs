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

use rustix::fs::{AtFlags, fstat, statat};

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
    if !ours(dir, name, file) {
        return Spoil::Foreign;
    }
    if !truncate_blocked() {
        let _ = file.set_len(0);
    }
    if !harmless(file) {
        overwrite(file);
    }
    if !harmless(file) {
        return Spoil::Kept;
    }
    let _ = super::sync_file(file);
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

fn ours(dir: &File, name: &str, file: &File) -> bool {
    let Ok(opened) = fstat(file) else {
        return false;
    };
    let Ok(named) = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    opened.st_dev == named.st_dev && opened.st_ino == named.st_ino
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
