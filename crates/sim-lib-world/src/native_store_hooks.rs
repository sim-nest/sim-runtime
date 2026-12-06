// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Test hooks for one native publication. Each hook runs once.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};

use rustix::fs::{RenameFlags, renameat_with};

pub(super) fn plant_ready_lock(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_PLANT_READY_LOCK").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return;
    };
    let text = format!("{}\n", "d".repeat(64));
    if file.write_all(text.as_bytes()).is_err() || !super::sync_file(&file) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return;
    }
    if renameat_with(dir, temp.as_str(), dir, ".lock", RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
    }
}

pub(super) fn replace_lock_after_flock(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_REPLACE_LOCK_AFTER_FLOCK").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return;
    };
    let text = format!("{}\n", "e".repeat(64));
    if file.write_all(text.as_bytes()).is_err() || !super::sync_file(&file) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return;
    }
    if renameat_with(dir, temp.as_str(), dir, ".lock", RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
    }
}

pub(super) fn rewrite_generation(lock: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_REWRITE_GENERATION").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Ok(mut file) = lock.try_clone() else {
        return;
    };
    if file.seek(SeekFrom::Start(0)).is_err() {
        return;
    }
    let text = format!("{}\n", "c".repeat(64));
    let _ = file.write_all(text.as_bytes());
    let _ = file.sync_all();
}

pub(super) fn fail_second_lock_sync() -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SECOND_LOCK_SYNC").is_none() {
        return false;
    }
    static SYNCS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    SYNCS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 1
}

static NEXT_LEDGER_MISS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_next_ledger_read_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_LEDGER_AFTER_PUT").is_some() {
        NEXT_LEDGER_MISS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_next_ledger_miss() -> bool {
    NEXT_LEDGER_MISS.swap(false, std::sync::atomic::Ordering::Relaxed)
}
