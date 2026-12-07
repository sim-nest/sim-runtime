// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Private directory creation for one native install.
//!
//! The writer keeps the directory descriptor it opened. A different inode
//! at the final name is moved aside. A failed parent sync does not leave
//! that substitute at the final name. A stat failure after the name is
//! published leaves that name in place. A swap before the first open is
//! not observed.

use std::fs::File;
use std::io::Read;

use rustix::fs::{
    AtFlags, FileType, Mode, OFlags, RenameFlags, fchmod, fstat, mkdirat, openat, renameat_with,
    statat, unlinkat,
};
use rustix::io::Errno;

pub(crate) fn ensure_private_root(path: &std::path::Path) -> bool {
    let Some(path) = super::plain_path(path) else {
        return false;
    };
    if super::open_state(&path, false).is_some() {
        return true;
    }
    match std::fs::symlink_metadata(&path) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            super::create_state(&path).is_some()
        }
        _ => false,
    }
}
pub(super) fn cleared_head(dir: &File, head: &File) -> bool {
    let _ = super::unlink_if_same(dir, "head", head);
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_UNREADABLE_HEAD").is_some() {
        return false;
    }
    super::name_absent(dir, "head")
}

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
    if published_rejected(parent, name, &created, &file, true) {
        return None;
    }
    if !finish_sync(parent, name) {
        match named_inode(parent, name, &created) {
            Named::Same => match second_stat(parent, name, &created) {
                SecondStat::Same => {
                    let _ = unlinkat(parent, name, AtFlags::REMOVEDIR);
                }
                SecondStat::Other => discard_other(parent, name),
                SecondStat::Unreadable => {}
            },
            Named::Other => discard_other(parent, name),
            Named::Unreadable => {}
        }
        let _ = super::sync_file(parent);
        return None;
    }
    if published_rejected(parent, name, &created, &file, false) {
        return None;
    }
    Some(file)
}

fn published_rejected(
    parent: &File,
    name: &std::ffi::OsStr,
    created: &rustix::fs::Stat,
    file: &File,
    sync: bool,
) -> bool {
    match named_inode(parent, name, created) {
        Named::Unreadable => true,
        Named::Other => discard_published(parent, name, sync),
        Named::Same => match held_dir(file) {
            Held::Private => false,
            Held::Unreadable => true,
            Held::Other => discard_published(parent, name, sync),
        },
    }
}

fn discard_published(parent: &File, name: &std::ffi::OsStr, sync: bool) -> bool {
    discard_other(parent, name);
    if sync {
        let _ = super::sync_directory(parent);
    }
    true
}

enum Held {
    Private,
    Other,
    Unreadable,
}

fn held_dir(file: &File) -> Held {
    #[cfg(test)]
    if let Some(forced) = force_held_stat(file) {
        return forced;
    }
    match fstat(file) {
        Ok(stat) if super::private_dir(&stat) => Held::Private,
        Ok(_) => Held::Other,
        Err(_) => Held::Unreadable,
    }
}

#[cfg(test)]
fn force_held_stat(dir: &File) -> Option<Held> {
    use std::io::Write;
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HELD_STAT")?;
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    if let Some(mut created) = super::exclusive_create(dir, "cooperator")
        && created.write_all(b"kept\n").is_ok()
    {
        let _ = super::sync_file(&created);
    }
    Some(Held::Unreadable)
}

enum Named {
    Same,
    Other,
    Unreadable,
}

fn named_inode(parent: &File, name: &std::ffi::OsStr, created: &rustix::fs::Stat) -> Named {
    #[cfg(test)]
    if let Some(forced) = force_dir_stat(parent, name) {
        return forced;
    }
    match statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if stat.st_dev == created.st_dev && stat.st_ino == created.st_ino => Named::Same,
        Ok(_) => Named::Other,
        Err(_) => Named::Unreadable,
    }
}

#[cfg(test)]
fn force_dir_stat(parent: &File, name: &std::ffi::OsStr) -> Option<Named> {
    use std::io::Write;
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_DIR_STAT")?;
    let text = name.to_string_lossy();
    if text.starts_with(".n.") {
        return None;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    if let Ok(fd) = openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        let dir = File::from(fd);
        if let Some(mut created) = super::exclusive_create(&dir, "cooperator")
            && created.write_all(b"kept\n").is_ok()
        {
            let _ = super::sync_file(&created);
        }
    }
    Some(Named::Unreadable)
}

fn finish_sync(parent: &File, name: &std::ffi::OsStr) -> bool {
    #[cfg(test)]
    if swap_final_for_test(parent, name) {
        return false;
    }
    #[cfg(test)]
    if fail_finish_sync() {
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

enum SecondStat {
    Same,
    Other,
    Unreadable,
}

fn second_stat(parent: &File, name: &std::ffi::OsStr, created: &rustix::fs::Stat) -> SecondStat {
    #[cfg(test)]
    if fail_second_stat() {
        return SecondStat::Unreadable;
    }
    #[cfg(test)]
    swap_during_remove(parent, name);
    match statat(parent, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if stat.st_dev == created.st_dev && stat.st_ino == created.st_ino => {
            SecondStat::Same
        }
        Ok(_) => SecondStat::Other,
        Err(_) => SecondStat::Unreadable,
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
fn fail_second_stat() -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_REMOVE_STAT").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
fn fail_finish_sync() -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
static SWAPPED_DURING_REMOVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn swapped_during_remove() -> bool {
    SWAPPED_DURING_REMOVE.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
fn swap_during_remove(parent: &File, name: &std::ffi::OsStr) {
    if std::env::var_os("SIM_WORLD_NATIVE_SWAP_DURING_REMOVE").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let aside = super::temp_name();
    if renameat_with(parent, name, parent, aside.as_str(), RenameFlags::NOREPLACE).is_err() {
        return;
    }
    if mkdirat(parent, name, Mode::from_raw_mode(0o700)).is_ok() {
        SWAPPED_DURING_REMOVE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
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

pub(super) fn temp_durably_removed(dir: &File, name: &str, file: &File) -> bool {
    #[cfg(test)]
    if super::hooks::fail_temp_unlink() {
        return false;
    }
    super::unlink_if_same(dir, name, file)
        && super::name_absent(dir, name)
        && super::sync_directory(dir)
}

/// Result of this create only. A later create has its own result.
pub(super) enum FreshCreate {
    Created(File),
    Absent,
    Retained,
}

pub(super) fn open_exclusive(dir: &File, name: &str) -> FreshCreate {
    #[cfg(test)]
    if super::hooks::consume_create_open() {
        return FreshCreate::Absent;
    }
    #[cfg(test)]
    if super::hooks::consume_linked_absent() {
        return open_error(dir, name, Errno::NOSPC);
    }
    #[cfg(test)]
    if super::hooks::consume_prelink_absent() {
        return open_error(dir, name, Errno::NOENT);
    }
    #[cfg(test)]
    if super::hooks::consume_linked_open_fail() {
        return match openat(
            dir,
            name,
            OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        ) {
            Ok(_) => open_error(dir, name, Errno::IO),
            Err(err) => open_error(dir, name, err),
        };
    }
    let fd = match openat(
        dir,
        name,
        OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    ) {
        Ok(fd) => fd,
        Err(err) => return open_error(dir, name, err),
    };
    finish_create(dir, name, File::from(fd))
}

fn open_error(dir: &File, name: &str, err: Errno) -> FreshCreate {
    if follows_link(err) || !super::name_absent(dir, name) {
        FreshCreate::Retained
    } else {
        FreshCreate::Absent
    }
}

#[cfg(test)]
fn replace_named_once(dir: &File, env: &str, once: &std::sync::atomic::AtomicBool) {
    if std::env::var_os(env).is_none() || once.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    super::hooks::replace_lock_now(dir);
}

fn note_replaced(hold: super::LockHold) -> super::LockHold {
    #[cfg(test)]
    if matches!(hold, super::LockHold::Replaced) {
        super::hooks::arm_lock_stat_off();
    }
    hold
}

pub(super) fn pre_seal_lock_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    if super::hooks::fail_pre_seal_lock_stat() {
        return super::LockHold::Unreadable;
    }
    #[cfg(test)]
    {
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        replace_named_once(dir, "SIM_WORLD_NATIVE_REPLACE_BEFORE_SEAL", &ONCE);
    }
    note_replaced(super::lock_hold(dir, lock))
}

pub(super) fn post_seal_lock_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    if super::hooks::fail_post_seal_lock_stat() {
        return super::LockHold::Unreadable;
    }
    #[cfg(test)]
    {
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        replace_named_once(dir, "SIM_WORLD_NATIVE_REPLACE_AFTER_SEAL", &ONCE);
    }
    note_replaced(super::lock_hold(dir, lock))
}

pub(super) fn view_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    {
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        replace_named_once(dir, "SIM_WORLD_NATIVE_REPLACE_BEFORE_SEAL_VIEW", &ONCE);
    }
    note_replaced(super::lock_hold(dir, lock))
}

pub(super) fn hold_temp(
    dir: &File,
    lock: &File,
    name: &str,
    file: &File,
) -> Option<super::head::HeadPut> {
    match super::lock_hold(dir, lock) {
        super::LockHold::Same => None,
        super::LockHold::Replaced => Some(super::head::removed_temp(dir, name, file, true)),
        super::LockHold::Unreadable => Some(super::head::removed_temp(dir, name, file, false)),
    }
}

fn follows_link(err: Errno) -> bool {
    !matches!(
        err,
        Errno::NOENT | Errno::NOTDIR | Errno::LOOP | Errno::NAMETOOLONG | Errno::EXIST
    )
}

#[cfg(test)]
pub(super) fn standing_lock_hold(dir: &File, lock: &File) -> super::LockHold {
    if std::env::var_os("SIM_WORLD_NATIVE_REPLACE_BEFORE_STANDING").is_some() {
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
            super::hooks::replace_lock_now(dir);
        }
    }
    if super::hooks::standing_lock_unreadable() {
        return super::LockHold::Unreadable;
    }
    let hold = super::lock_hold(dir, lock);
    if matches!(hold, super::LockHold::Replaced) {
        super::hooks::arm_lock_stat_off();
    }
    hold
}

fn finish_create(dir: &File, name: &str, file: File) -> FreshCreate {
    #[cfg(test)]
    if super::hooks::consume_create_stat() {
        return discard_create(dir, name, &file);
    }
    if fchmod(&file, Mode::from_raw_mode(0o600)).is_err() {
        return discard_create(dir, name, &file);
    }
    let Ok(stat) = fstat(&file) else {
        return discard_create(dir, name, &file);
    };
    if super::mode_bits(stat.st_mode) != 0o600 {
        return discard_create(dir, name, &file);
    }
    FreshCreate::Created(file)
}

fn discard_create(dir: &File, name: &str, file: &File) -> FreshCreate {
    if temp_durably_removed(dir, name, file) {
        FreshCreate::Absent
    } else {
        FreshCreate::Retained
    }
}

pub(super) fn sync_reread(file: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_REREAD").is_some() {
        return false;
    }
    super::sync_file(file)
}

pub(super) fn read_named(dir: &File, name: &str) -> Option<String> {
    let file = match openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => File::from(fd),
        Err(_) => return None,
    };
    let stat = fstat(&file).ok()?;
    if !FileType::from_raw_mode(stat.st_mode).is_file()
        || super::mode_bits(stat.st_mode) != 0o600
        || stat.st_nlink != 1
        || stat.st_size != 72
    {
        return None;
    }
    if !sync_reread(&file) {
        return None;
    }
    let mut bytes = vec![0_u8; 72];
    let mut owned = file.try_clone().ok()?;
    owned.read_exact(&mut bytes).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let id = text.strip_prefix("sha256 ")?.strip_suffix('\n')?;
    super::stage::lower_hex(id).then(|| id.to_owned())
}

pub(super) fn prior_create(dir: &File, name: &str) -> Option<File> {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_PRIOR_CREATE").is_some() {
        return None;
    }
    super::exclusive_create(dir, name)
}

pub(super) fn clear_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_REPLACE_BEFORE_CLEAR", false);
    super::lock_hold(dir, lock)
}

pub(super) fn drop_head_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_REPLACE_BEFORE_DROP_HEAD", false);
    super::stage::stat_hold(dir, lock, "SIM_WORLD_NATIVE_FAIL_DROP_HEAD_LOCK_STAT")
}

pub(super) fn withdraw_replaced(dir: &File, lock: &File) -> bool {
    #[cfg(test)]
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_REPLACE_BEFORE_WITHDRAW", true);
    matches!(super::lock_hold(dir, lock), super::LockHold::Replaced)
}

pub(super) fn stopped_receipt(dir: &File, lock: &File) -> super::head::HeadPut {
    #[cfg(test)]
    super::hooks::arm_stopped_stat();
    if matches!(super::lock_hold(dir, lock), super::LockHold::Replaced) {
        super::head::HeadPut::Rejected
    } else {
        super::head::HeadPut::Unconfirmed
    }
}

pub(super) fn line_if_kept(kept: bool) -> super::commit::LinePublish {
    if kept {
        super::commit::LinePublish::Failed
    } else {
        super::commit::LinePublish::Replaced
    }
}

#[cfg(test)]
pub(super) fn replace_before_restore(dir: &File) {
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_REPLACE_BEFORE_RESTORE", false);
}

#[cfg(test)]
pub(super) fn replace_before_recover(dir: &File) {
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_REPLACE_BEFORE_RECOVER", false);
}

#[cfg(test)]
pub(super) fn replace_before_seal_copy(dir: &File) {
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_REPLACE_BEFORE_SEAL_COPY", false);
}

#[cfg(test)]
static AFTER_REPLACE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn note_replaced_lock() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_REPLACE").is_some() {
        AFTER_REPLACE.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(super) fn replace_stat_off() -> bool {
    AFTER_REPLACE.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn bound_line(dir: &File, lock: &File) -> Option<super::commit::LinePublish> {
    match super::lock_hold(dir, lock) {
        super::LockHold::Same => None,
        super::LockHold::Replaced => Some(super::commit::LinePublish::Replaced),
        super::LockHold::Unreadable => Some(super::commit::LinePublish::Failed),
    }
}

#[cfg(test)]
pub(super) fn replace_between_receipts(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_REPLACE_BETWEEN_RECEIPTS").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    super::hooks::replace_lock_now(dir);
}
