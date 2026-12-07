// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Attempt-bound hold for one repair acknowledgement.
//!
//! The hold is a stable name, not a random link. Fresh zero work accepts
//! `done` only while that name is absent. A same-inode hold is the pending
//! journal recovery of a genuine done record. A different inode is the
//! original body saved before a done rename. Failed cleanup leaves the
//! hold, so a visible `done` alone does not promote the attempt.

use std::fs::File;

use rustix::fs::{AtFlags, RenameFlags, linkat, renameat_with, statat, unlinkat};
use rustix::io::Errno;

enum Hold {
    Absent,
    Same,
    Different,
    Unreadable,
}

pub(super) fn pending(dir: &File, kind: &str, case: &str) -> bool {
    !matches!(relation(dir, &super::record_name(kind, case)), Hold::Absent)
}

pub(super) fn pin_same(dir: &File, kind: &str, case: &str) -> bool {
    let name = super::record_name(kind, case);
    match relation(dir, &name) {
        Hold::Absent => link_hold(dir, &name),
        Hold::Same => super::super::sync_directory(dir),
        Hold::Different | Hold::Unreadable => false,
    }
}

pub(super) fn finish_done(dir: &File, kind: &str, case: &str) -> bool {
    let name = super::record_name(kind, case);
    match relation(dir, &name) {
        Hold::Absent => true,
        Hold::Same => release(dir, &name),
        Hold::Different => {
            let _ = restore(dir, &name);
            false
        }
        Hold::Unreadable => false,
    }
}

pub(super) fn pin_before_done(dir: &File, name: &str) -> bool {
    match relation(dir, name) {
        Hold::Absent => link_hold(dir, name),
        Hold::Same => super::super::sync_directory(dir),
        Hold::Different => true,
        Hold::Unreadable => false,
    }
}

pub(super) fn after_done(dir: &File, name: &str, published: bool) -> bool {
    if published {
        return release(dir, name);
    }
    if matches!(relation(dir, name), Hold::Different) {
        let _ = restore(dir, name);
    }
    false
}

fn link_hold(dir: &File, name: &str) -> bool {
    let hold = hold_name(name);
    linkat(dir, name, dir, hold.as_str(), AtFlags::empty()).is_ok()
        && super::super::sync_directory(dir)
}

fn release(dir: &File, name: &str) -> bool {
    let hold = hold_name(name);
    match unlinkat(dir, hold.as_str(), AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => {}
        Err(_) => return false,
    }
    super::super::sync_directory(dir) && super::super::name_absent(dir, &hold)
}

fn restore(dir: &File, name: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_RESTORE").is_some() {
        return false;
    }
    let hold = hold_name(name);
    renameat_with(dir, hold.as_str(), dir, name, RenameFlags::empty()).is_ok()
        && super::super::sync_directory(dir)
}

fn relation(dir: &File, name: &str) -> Hold {
    let Ok(named) = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return Hold::Unreadable;
    };
    let hold = hold_name(name);
    match statat(dir, hold.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Hold::Absent,
        Err(_) => Hold::Unreadable,
        Ok(saved) if saved.st_dev == named.st_dev && saved.st_ino == named.st_ino => Hold::Same,
        Ok(_) => Hold::Different,
    }
}

fn hold_name(name: &str) -> String {
    format!("{name}.hold")
}
