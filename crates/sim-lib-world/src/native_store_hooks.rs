// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Test hooks for one native publication. Each hook runs once.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};

use rustix::fs::{AtFlags, RenameFlags, renameat_with, unlinkat};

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

static FINAL_MARKER_FAILS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_final_marker_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_FINAL_MARKER").is_some() {
        FINAL_MARKER_FAILS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_final_marker_fail() -> bool {
    FINAL_MARKER_FAILS.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn rewind_prior_guard(dir: &File, prior: &[u8]) {
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_ON_PRIOR_GUARD").is_none() || prior.is_empty() {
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
    if file.write_all(prior).is_err()
        || renameat_with(dir, temp.as_str(), dir, "ledger", RenameFlags::empty()).is_err()
    {
        let _ = super::unlink_if_same(dir, &temp, &file);
    }
}

pub(super) fn detach_prior_guard(dir: &File) -> bool {
    use rustix::fs::{Mode, OFlags, openat};
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_ON_PRIOR_GUARD").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    let replacement = super::temp_name();
    if super::exclusive_create(dir, &replacement).is_none() {
        return false;
    }
    if renameat_with(
        dir,
        replacement.as_str(),
        dir,
        ".lock",
        RenameFlags::empty(),
    )
    .is_err()
    {
        return false;
    }
    let Ok(fd) = openat(
        dir,
        "ledger",
        OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return true;
    };
    let mut ledger = File::from(fd);
    let _ = ledger.set_len(0);
    let _ = ledger.write_all(b"kept-ledger\n");
    let _ = ledger.sync_all();
    true
}

static SECOND_VIEW_SYNC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_second_view_sync() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SECOND_VIEW_SYNC").is_some() {
        SECOND_VIEW_SYNC.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_second_view_sync() -> bool {
    SECOND_VIEW_SYNC.swap(false, std::sync::atomic::Ordering::Relaxed)
}

static SECOND_MARKER_READ: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_second_marker_read() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SECOND_MARKER_READ").is_some() {
        SECOND_MARKER_READ.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_second_marker_read() -> bool {
    SECOND_MARKER_READ.swap(false, std::sync::atomic::Ordering::Relaxed)
}

static ALREADY_VIEW_SYNC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_already_view_sync() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_ALREADY_VIEW_SYNC").is_some() {
        ALREADY_VIEW_SYNC.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_already_view_sync() -> bool {
    ALREADY_VIEW_SYNC.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn consume_marker_read_fail() -> bool {
    consume_final_marker_fail() || consume_marker_classify_fail() || consume_second_marker_read()
}

pub(super) fn consume_directory_view_sync() -> bool {
    consume_second_view_sync() || consume_already_view_sync() || consume_drop_head_sync()
}

static MARKER_CLASSIFY_FAILS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_marker_classify_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_MARKER_CLASSIFY").is_some() {
        MARKER_CLASSIFY_FAILS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_marker_classify_fail() -> bool {
    MARKER_CLASSIFY_FAILS.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn fail_post_seal_generation() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_POST_SEAL_GENERATION").is_some()
}

pub(super) fn fail_post_head_lock_stat() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_POST_HEAD_LOCK_STAT").is_some()
}

pub(super) fn fail_pre_seal_lock_stat() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_PRE_SEAL_LOCK_STAT").is_some()
}

pub(super) fn fail_standing_generation() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_STANDING_GENERATION").is_some()
}

pub(super) fn fail_post_seal_lock_stat() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_POST_SEAL_LOCK_STAT").is_some()
}

pub(super) fn repeated_generation_fails(id: &str) -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_REREAD_GENERATION").is_none() {
        return false;
    }
    if id.len() != 64 || !id.bytes().all(|byte| byte == b'c') {
        return false;
    }
    static SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    SEEN.swap(true, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn rewrite_seal_generation(lock: &File) {
    rewrite_once(lock, "SIM_WORLD_NATIVE_REWRITE_SEAL_GENERATION");
}

pub(super) fn rewrite_standing_generation(lock: &File) {
    rewrite_once(lock, "SIM_WORLD_NATIVE_REWRITE_STANDING_GENERATION");
}

fn rewrite_once(lock: &File, name: &str) {
    if std::env::var_os(name).is_none() {
        return;
    }
    static SEAL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static STANDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let once = if name.ends_with("SEAL_GENERATION") {
        &SEAL
    } else {
        &STANDING
    };
    if once.swap(true, std::sync::atomic::Ordering::Relaxed) {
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

pub(super) fn extend_held_head(head: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_EXTEND_HELD_HEAD").is_none() {
        return;
    }
    let Ok(mut file) = head.try_clone() else {
        return;
    };
    if file.seek(SeekFrom::End(0)).is_err() {
        return;
    }
    let _ = file.write_all(b"x");
}

pub(super) fn rewrite_generation_early(lock: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_REWRITE_BEFORE_VIEW").is_none() {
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

pub(super) fn detach_after_line(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_AFTER_LINE").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let replacement = super::temp_name();
    if super::exclusive_create(dir, &replacement).is_none() {
        return;
    }
    let _ = renameat_with(
        dir,
        replacement.as_str(),
        dir,
        ".lock",
        RenameFlags::empty(),
    );
}

pub(super) fn drop_seal_before_clear(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_SEAL_BEFORE_CLEAR").is_some() {
        let _ = unlinkat(dir, "seal", AtFlags::empty());
    }
}

pub(super) fn detach_before_head_withdraw(dir: &File) -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD_WITHDRAW").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    let replacement = super::temp_name();
    if super::exclusive_create(dir, &replacement).is_none() {
        return false;
    }
    let _ = renameat_with(
        dir,
        replacement.as_str(),
        dir,
        ".lock",
        RenameFlags::empty(),
    );
    true
}

pub(super) fn fail_seal_create() -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn detach_during_marker_sync(dir: &File) -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_DURING_MARKER_SYNC").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    let replacement = super::temp_name();
    if super::exclusive_create(dir, &replacement).is_none() {
        return false;
    }
    renameat_with(
        dir,
        replacement.as_str(),
        dir,
        ".lock",
        RenameFlags::empty(),
    )
    .is_ok()
}

pub(super) fn standing_lock_unreadable() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_STANDING_LOCK_STAT").is_some()
}

pub(super) fn fail_withdraw_lock_stat() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_WITHDRAW_LOCK_STAT").is_some()
}

pub(super) fn fail_published_generation() -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_PUBLISHED_GENERATION").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn drop_seal_before_release(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_SEAL_BEFORE_RELEASE").is_some() {
        let _ = unlinkat(dir, "seal", AtFlags::empty());
    }
}

pub(super) fn fail_head_unlink() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HEAD_UNLINK").is_some()
}

pub(super) fn fail_head_directory_sync() -> bool {
    #[cfg(test)]
    {
        use std::sync::atomic::{AtomicU8, Ordering};
        static CALLS: AtomicU8 = AtomicU8::new(0);
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        if call == 0 {
            std::env::var_os("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC").is_some()
        } else {
            std::env::var_os("SIM_WORLD_NATIVE_FAIL_HEAD_WITHDRAW_SYNC").is_some()
        }
    }
    #[cfg(not(test))]
    {
        false
    }
}

pub(super) fn fail_seal_unlink() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_UNLINK").is_some()
}

static DROP_HEAD_SYNC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_drop_head_sync() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_DROP_HEAD_SYNC").is_some() {
        DROP_HEAD_SYNC.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_DROP_AFTER_LOCK").is_some() {
        DROP_AFTER_LOCK.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_drop_head_sync() -> bool {
    DROP_HEAD_SYNC.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn marker_lock_unreadable() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT").is_some()
}

pub(super) fn arm_stopped_stat() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_STOPPED_LOCK_STAT").is_some() {
        DROP_AFTER_LOCK.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn fail_withdraw_directory_sync() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_WITHDRAW_DIR_SYNC").is_some()
}

pub(super) fn replace_lock_during_release(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_REPLACE_LOCK_DURING_RELEASE").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let replacement = super::temp_name();
    if super::exclusive_create(dir, &replacement).is_none() {
        return;
    }
    let _ = renameat_with(
        dir,
        replacement.as_str(),
        dir,
        ".lock",
        RenameFlags::empty(),
    );
}

pub(super) fn replace_named_lock(dir: &File, env: &str, after: bool) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static AFTER: AtomicBool = AtomicBool::new(false);
    static BEFORE: AtomicBool = AtomicBool::new(false);
    let once = if after { &AFTER } else { &BEFORE };
    if std::env::var_os(env).is_none() || once.swap(true, Ordering::Relaxed) {
        return;
    }
    let replacement = super::temp_name();
    if super::exclusive_create(dir, &replacement).is_none() {
        return;
    }
    let _ = renameat_with(
        dir,
        replacement.as_str(),
        dir,
        ".lock",
        RenameFlags::empty(),
    );
}

pub(super) fn seal_directory_blocked(dir: &File) -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC").is_some() {
        return true;
    }
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_DURING_SEAL_SYNC").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    let replacement = super::temp_name();
    if super::exclusive_create(dir, &replacement).is_some() {
        let _ = renameat_with(
            dir,
            replacement.as_str(),
            dir,
            ".lock",
            RenameFlags::empty(),
        );
    }
    true
}

static DROP_AFTER_LOCK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn consume_drop_after_lock() -> bool {
    DROP_AFTER_LOCK.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn fail_temp_unlink() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_TEMP_UNLINK").is_some()
}

static CREATE_STAT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_create_stat(env: &str) {
    if std::env::var_os(env).is_some() {
        CREATE_STAT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_create_stat() -> bool {
    CREATE_STAT.swap(false, std::sync::atomic::Ordering::Relaxed)
}

static CREATE_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_create_open() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_CREATE_OPEN").is_some() {
        CREATE_OPEN.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_create_open() -> bool {
    CREATE_OPEN.swap(false, std::sync::atomic::Ordering::Relaxed)
}

static LINKED_OPEN_FAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static LINKED_ABSENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PRELINK_ABSENT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_linked_open_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_OPEN_AFTER_LINK").is_some() {
        LINKED_OPEN_FAIL.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_OPEN_LINKED_ABSENT").is_some() {
        LINKED_ABSENT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_OPEN_PRELINK_ABSENT").is_some() {
        PRELINK_ABSENT.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_linked_open_fail() -> bool {
    LINKED_OPEN_FAIL.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn consume_linked_absent() -> bool {
    LINKED_ABSENT.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn consume_prelink_absent() -> bool {
    PRELINK_ABSENT.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn replace_before_post_marker(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_REPLACE_BEFORE_POST_MARKER").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    replace_lock_now(dir);
}

pub(super) fn replace_after_receipt_unlink(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_REPLACE_AFTER_RECEIPT_UNLINK").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    replace_lock_now(dir);
}

pub(super) fn fail_seal_write() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_WRITE").is_some()
}

pub(super) fn fail_seal_rename() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_RENAME").is_some()
}

static REPLACE_DURING_SYNC: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_replace_during_sync() {
    if std::env::var_os("SIM_WORLD_NATIVE_REPLACE_DURING_TEMP_SYNC").is_some() {
        REPLACE_DURING_SYNC.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn consume_replace_during_sync() -> bool {
    REPLACE_DURING_SYNC.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn replace_lock_now(dir: &File) {
    let replacement = super::temp_name();
    if super::exclusive_create(dir, &replacement).is_none() {
        return;
    }
    let _ = renameat_with(
        dir,
        replacement.as_str(),
        dir,
        ".lock",
        RenameFlags::empty(),
    );
}

static LOCK_STAT_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn arm_lock_stat_off() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP").is_some() {
        LOCK_STAT_OFF.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) fn lock_stat_off() -> bool {
    LOCK_STAT_OFF.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn mark_withdraw_sync(dir: &File) {
    use std::io::Write;
    if std::env::var_os("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC").is_none() {
        return;
    }
    let Some(mut file) = super::exclusive_create(dir, "withdraw-synced") else {
        return;
    };
    let _ = file.write_all(b"synced\n");
}

#[cfg(test)]
static HELD_LEDGER_FAILS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn arm_held_ledger_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HELD_LEDGER").is_some() {
        HELD_LEDGER_FAILS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(super) fn held_ledger_blocked() -> bool {
    HELD_LEDGER_FAILS.load(std::sync::atomic::Ordering::Relaxed)
}
