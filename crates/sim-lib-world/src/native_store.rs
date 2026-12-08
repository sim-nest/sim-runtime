// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Durable committed cases for a later process.
//!
//! A converged law, a recovery, and a native delivery record their commit
//! under the native state directory. Each install puts a fresh publication
//! id, the lock inode, and the lock generation in the ledger, then
//! publishes `head` and `seal` with the SHA-256 of those bytes. A later
//! process accepts a law only when the seal matches that head, the lock
//! generation still matches, and the marker is the committed bytes. A
//! ledger without that seal is not a commit. A missing ledger is a first write. An empty,
//! malformed, or unreadable ledger is not. Readers open the ledger and the
//! head without blocking and accept only regular files. The private directory
//! is opened
//! before its parent is synced. A different inode published under the final
//! name is moved aside. The owner of the private directory is the trusted
//! writer. An early native case writes nothing. Tests without
//! `SIM_WORLD_NATIVE_DIR` keep process memory. A production process with no
//! home directory does not report retention.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, fchmod, flock, fstat, fsync, open, openat,
    statat, unlinkat,
};
#[cfg(test)]
use rustix::fs::{RenameFlags, renameat_with};
use rustix::io::Errno;

const MARKER: &[u8] = b"committed\n";
const PENDING: &[u8] = b"pending!!\n";
const LEDGER_LIMIT: u64 = 512;

enum Place {
    MemoryOnly,
    Unavailable,
    Dir(PathBuf),
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MarkerKind {
    Absent,
    Pending,
    Committed,
    Foreign,
    Unreadable,
}

/// Records one committed case.
///
/// Returns false when the case is not a published law, the directory is not
/// private, or the record cannot be flushed. The caller then reports that
/// the case was not retained and does not keep the process slot.
pub(crate) fn note_committed(kind: &str, case: &str) -> bool {
    note_at(place(), kind, case, true)
}

pub(crate) fn note_prepared(kind: &str, case: &str) -> bool {
    note_at(place(), kind, case, false)
}

pub(crate) fn note_finished(kind: &str, case: &str) -> bool {
    if !law(kind, case) {
        return false;
    }
    match place() {
        Place::MemoryOnly => true,
        Place::Unavailable => false,
        Place::Dir(dir) => repair::finish_open(&dir, kind, case),
    }
}

fn note_at(place: Place, kind: &str, case: &str, close: bool) -> bool {
    if !law(kind, case) {
        return false;
    }
    match place {
        Place::MemoryOnly => true,
        Place::Unavailable => false,
        Place::Dir(dir) => repair::retain_closing(&dir, kind, case, close),
    }
}

/// Reports whether this exact published law is committed on disk.
pub(crate) fn has_committed(kind: &str, case: &str) -> bool {
    if !law(kind, case) {
        return false;
    }
    let Place::Dir(dir) = place() else {
        return false;
    };
    let Some(dir) = open_state(&dir, false) else {
        return false;
    };
    let Some(lock) = lock_file(&dir, false) else {
        return false;
    };
    synced_commit(&dir, &lock, kind, case)
}

fn place() -> Place {
    place_from(
        std::env::var_os("SIM_WORLD_NATIVE_DIR").as_deref(),
        std::env::var_os("HOME").as_deref(),
        cfg!(test),
    )
}

fn place_from(
    explicit: Option<&std::ffi::OsStr>,
    home: Option<&std::ffi::OsStr>,
    memory_only: bool,
) -> Place {
    if let Some(value) = explicit.filter(|value| !value.is_empty()) {
        return Place::Dir(PathBuf::from(value));
    }
    if memory_only {
        return Place::MemoryOnly;
    }
    match home {
        Some(value) if !value.is_empty() => {
            let mut path = PathBuf::from(value);
            path.extend([".local", "state", "sim", "world-native"]);
            Place::Dir(path)
        }
        _ => Place::Unavailable,
    }
}

fn law(kind: &str, case: &str) -> bool {
    laws(kind).contains(&case)
}

fn laws(kind: &str) -> &'static [&'static str] {
    match kind {
        "converge" => &["honest", "invalidate", "oscillate", "parallel", "preserve"],
        "recover" => &["admit", "descent", "image", "plan", "stop"],
        "deliver" => &["native"],
        _ => &[],
    }
}

fn synced_commit(dir: &File, lock: &File, kind: &str, case: &str) -> bool {
    let name = format!("{kind}-{case}");
    let held = committed_laws(dir, lock).is_some_and(|(entries, generation)| {
        let matched = repair::store_matches(dir, lock, kind, case, &entries)
            && matches!(classify(dir, &name), MarkerKind::Committed);
        #[cfg(test)]
        detach_after_laws(dir);
        #[cfg(test)]
        hooks::rewrite_generation(lock);
        matched && same_generation(lock, &generation)
    });
    held && lock_bound(dir, lock) && repair::settled(dir, kind, case)
}

fn committed_laws(dir: &File, lock: &File) -> Option<(Vec<String>, String)> {
    stage::laws(dir, lock)
}

fn same_generation(lock: &File, generation_id: &str) -> bool {
    head::generation(lock).as_deref() == Some(generation_id)
}

fn exclusive_create(dir: &File, name: &str) -> Option<File> {
    match dir::open_exclusive(dir, name) {
        dir::FreshCreate::Created(file) => Some(file),
        dir::FreshCreate::Absent | dir::FreshCreate::Retained => None,
    }
}

pub(super) fn lock_kept(dir: &File, lock: &File) -> bool {
    !matches!(lock_hold(dir, lock), LockHold::Replaced)
}

fn unlink_if_same(dir: &File, name: &str, file: &File) -> bool {
    let Ok(opened) = fstat(file) else {
        return false;
    };
    let Ok(named) = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    if opened.st_dev != named.st_dev || opened.st_ino != named.st_ino {
        return false;
    }
    unlinkat(dir, name, AtFlags::empty()).is_ok()
}

fn classify(dir: &File, name: &str) -> MarkerKind {
    let stat = match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(Errno::NOENT) => return MarkerKind::Absent,
        Err(_) => return MarkerKind::Unreadable,
    };
    if !private_file(&stat) || stat.st_size != MARKER.len() as i64 {
        return MarkerKind::Foreign;
    }
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return MarkerKind::Unreadable;
    };
    let mut file = File::from(fd);
    let Ok(opened) = fstat(&file) else {
        return MarkerKind::Unreadable;
    };
    if opened.st_dev != stat.st_dev
        || opened.st_ino != stat.st_ino
        || !private_file(&opened)
        || opened.st_size != MARKER.len() as i64
    {
        return MarkerKind::Foreign;
    }
    if !spoil::sync_marker_read(&file) {
        return MarkerKind::Unreadable;
    }
    let mut buf = [0_u8; 10];
    match file.read(&mut buf) {
        Ok(10) if buf.as_slice() == MARKER => MarkerKind::Committed,
        Ok(10) if buf.as_slice() == PENDING => MarkerKind::Pending,
        Ok(_) => MarkerKind::Foreign,
        Err(_) => MarkerKind::Unreadable,
    }
}

fn pending_fd(file: &File) -> bool {
    let Ok(stat) = fstat(file) else {
        return false;
    };
    if !private_file(&stat) || stat.st_size != PENDING.len() as i64 {
        return false;
    }
    let mut buf = [0_u8; 10];
    let mut owned = file.try_clone().ok();
    let Some(reader) = owned.as_mut() else {
        return false;
    };
    reader.seek(SeekFrom::Start(0)).is_ok()
        && matches!(reader.read(&mut buf), Ok(10))
        && buf.as_slice() == PENDING
}

pub(super) fn open_state(path: &Path, create: bool) -> Option<File> {
    let path = plain_path(path)?;
    match open(
        &path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let file = File::from(fd);
            (private_dir_file(&file) && sync_parent(&path).is_some()).then_some(file)
        }
        Err(Errno::NOENT) if create => create_state(&path),
        Err(_) => None,
    }
}

fn sync_parent(path: &Path) -> Option<()> {
    if repair::parent_sync_blocked(path) {
        return None;
    }
    let parent = open_dir(parent_path(path))?;
    sync_file(&parent).then_some(())
}

pub(super) fn create_state(path: &Path) -> Option<File> {
    let path = plain_path(path)?;
    let name = path.file_name()?;
    let parent_fd = ensure_dir(parent_path(&path))?;
    dir::mkdir_private(&parent_fd, name)
}

fn ensure_dir(path: &Path) -> Option<File> {
    if let Some(file) = open_dir(path) {
        return Some(file);
    }
    if path == Path::new("/") || path == Path::new(".") {
        return None;
    }
    let parent = parent_path(path);
    if parent == path {
        return None;
    }
    let name = path.file_name()?;
    let parent_fd = ensure_dir(parent)?;
    dir::mkdir_private(&parent_fd, name)
}

fn parent_path(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

fn open_dir(path: &Path) -> Option<File> {
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let file = File::from(fd);
    let stat = fstat(&file).ok()?;
    FileType::from_raw_mode(stat.st_mode)
        .is_dir()
        .then_some(file)
}

pub(super) fn lock_file(dir: &File, write: bool) -> Option<File> {
    let before = fstat(dir).ok()?;
    if !private_dir(&before) {
        return None;
    }
    if write {
        ensure_lock(dir)?;
    }
    let fd = openat(
        dir,
        ".lock",
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let file = File::from(fd);
    if write && fchmod(&file, Mode::from_raw_mode(0o600)).is_err() {
        return None;
    }
    let operation = if write {
        FlockOperation::LockExclusive
    } else {
        FlockOperation::LockShared
    };
    flock(&file, operation).ok()?;
    // The generation is durable only after a sync while this flock is held.
    // A sync before the flock can observe bytes a cooperator has not synced.
    if !sync_lock_file(&file) {
        return None;
    }
    let after = fstat(dir).ok()?;
    let locked = fstat(&file).ok()?;
    let named = statat(dir, ".lock", AtFlags::SYMLINK_NOFOLLOW).ok()?;
    if after.st_dev != before.st_dev
        || after.st_ino != before.st_ino
        || !private_dir(&after)
        || locked.st_dev != named.st_dev
        || locked.st_ino != named.st_ino
        || !lock_ok(&locked)
        || head::generation(&file).is_none()
    {
        return None;
    }
    Some(file)
}

fn ensure_lock(dir: &File) -> Option<()> {
    head::ensure_ready_lock(dir)
}

fn open_lock(dir: &File) -> Option<File> {
    let fd = openat(
        dir,
        ".lock",
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    Some(File::from(fd))
}

fn lock_ready(dir: &File) -> bool {
    let Ok(fd) = openat(
        dir,
        ".lock",
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let file = File::from(fd);
    let Ok(stat) = fstat(&file) else {
        return false;
    };
    lock_ok(&stat) && sync_lock_file(&file) && head::generation(&file).is_some()
}

pub(super) fn sync_lock_file(file: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_LOCK_SYNC").is_some() {
        return false;
    }
    #[cfg(test)]
    if hooks::fail_second_lock_sync() {
        return false;
    }
    sync_file(file)
}

#[cfg(test)]
static PUBLISHED_LEDGER_BLOCK: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn arm_published_ledger_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_PUBLISHED_LEDGER").is_some() {
        PUBLISHED_LEDGER_BLOCK.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

fn private_dir(stat: &rustix::fs::Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode).is_dir() && mode_bits(stat.st_mode) == 0o700
}

fn private_dir_file(file: &File) -> bool {
    fstat(file).ok().is_some_and(|stat| private_dir(&stat))
}

fn private_file(stat: &rustix::fs::Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode).is_file()
        && mode_bits(stat.st_mode) == 0o600
        && stat.st_nlink == 1
}

fn lock_ok(stat: &rustix::fs::Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode).is_file()
        && mode_bits(stat.st_mode) == 0o600
        && stat.st_nlink == 1
        && stat.st_size >= 0
        && stat.st_size as u64 <= LEDGER_LIMIT
}

fn mode_bits(mode: rustix::fs::RawMode) -> u32 {
    Mode::from_raw_mode(mode).bits() & 0o7777
}

pub(super) enum LockHold {
    Same,
    Replaced,
    Unreadable,
}
pub(super) fn lock_hold(dir: &File, lock: &File) -> LockHold {
    #[cfg(test)]
    if hooks::lock_stat_off() || hooks::consume_drop_after_lock() || dir::replace_stat_off() {
        return LockHold::Unreadable;
    }
    #[cfg(test)]
    detach_lock_for_test(dir);
    let Ok(opened) = fstat(lock) else {
        return LockHold::Unreadable;
    };
    let Ok(named) = statat(dir, ".lock", AtFlags::SYMLINK_NOFOLLOW) else {
        return LockHold::Unreadable;
    };
    if opened.st_dev == named.st_dev
        && opened.st_ino == named.st_ino
        && lock_ok(&opened)
        && lock_ok(&named)
    {
        LockHold::Same
    } else {
        #[cfg(test)]
        dir::note_replaced_lock();
        LockHold::Replaced
    }
}
fn lock_bound(dir: &File, lock: &File) -> bool {
    matches!(lock_hold(dir, lock), LockHold::Same)
}
pub(super) fn lock_after_head(dir: &File, lock: &File) -> LockHold {
    #[cfg(test)]
    if hooks::fail_post_head_lock_stat() {
        return LockHold::Unreadable;
    }
    lock_hold(dir, lock)
}

pub(super) fn release_new_head(dir: &File, head: &File) -> bool {
    unlink_if_same(dir, "head", head) && name_absent(dir, "head") && sync_directory(dir)
}

fn sync_file(file: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SYNC").is_some() {
        return false;
    }
    fsync(file).is_ok()
}

fn sync_marker(file: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_MARKER_SYNC").is_some() {
        return false;
    }
    sync_file(file)
}

fn sync_directory(file: &File) -> bool {
    #[cfg(test)]
    if hooks::consume_replace_during_sync() {
        hooks::replace_lock_now(file);
    }
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_POST_SYNC").is_some() {
        return false;
    }
    #[cfg(test)]
    if hooks::consume_directory_view_sync() {
        return false;
    }
    sync_file(file)
}

fn temp_name() -> String {
    format!(
        ".n.{}.{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    )
}

pub(super) fn plain_path(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let mut plain = PathBuf::new();
    let mut dot = false;
    for component in path.components() {
        match component {
            Component::RootDir => plain.push("/"),
            Component::CurDir => dot = true,
            Component::Normal(part) => plain.push(part),
            Component::Prefix(_) | Component::ParentDir => return None,
        }
    }
    if plain.as_os_str().is_empty() {
        dot.then(|| PathBuf::from("."))
    } else {
        Some(plain)
    }
}

fn parse_ledger(bytes: &[u8]) -> Option<Vec<String>> {
    head::parse(bytes).map(|parsed| parsed.laws)
}

enum LedgerRead {
    Absent,
    Present(Vec<u8>),
}

fn read_ledger(dir: &File) -> Option<LedgerRead> {
    #[cfg(test)]
    if hooks::consume_next_ledger_miss() {
        return None;
    }
    #[cfg(test)]
    if PUBLISHED_LEDGER_BLOCK.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let file = match openat(
        dir,
        "ledger",
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => File::from(fd),
        Err(Errno::NOENT) => return Some(LedgerRead::Absent),
        Err(_) => return None,
    };
    let stat = fstat(&file).ok()?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return None;
    }
    if !sync_file(&file) {
        return None;
    }
    lock_bytes(&file).map(LedgerRead::Present)
}

#[cfg(test)]
fn detach_lock_for_test(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_LOCK").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let replacement = temp_name();
    if exclusive_create(dir, &replacement).is_none() {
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

#[cfg(test)]
fn detach_after_laws(dir: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_AFTER_LAWS").is_none() {
        return;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let replacement = temp_name();
    if exclusive_create(dir, &replacement).is_none() {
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

#[cfg(test)]
pub(super) fn published_other() -> bool {
    dir::published_other()
}

fn lock_bytes(lock: &File) -> Option<Vec<u8>> {
    let stat = fstat(lock).ok()?;
    if !lock_ok(&stat) {
        return None;
    }
    let mut owned = lock.try_clone().ok()?;
    owned.seek(SeekFrom::Start(0)).ok()?;
    let mut bytes = vec![0_u8; stat.st_size as usize];
    if owned.read(&mut bytes).ok()? != bytes.len() {
        return None;
    }
    Some(bytes)
}

pub(super) fn name_absent(dir: &File, name: &str) -> bool {
    matches!(
        statat(dir, name, AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    )
}

pub(super) fn hex_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

#[path = "native_store_dir.rs"]
mod dir;

pub(crate) use dir::ensure_private_root;

#[path = "native_store_stage.rs"]
mod stage;

#[path = "native_store_commit.rs"]
mod commit;

#[path = "native_store_head.rs"]
mod head;

#[path = "native_store_spoil.rs"]
mod spoil;

#[path = "native_store_repair.rs"]
mod repair;
pub(super) use repair::{generation_unreadable, journal_generation_current, verified_generation};

#[cfg(test)]
#[path = "native_store_hooks.rs"]
mod hooks;

#[cfg(test)]
#[path = "native_store_tests.rs"]
mod tests;
