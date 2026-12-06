// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Durable committed cases for a later process.
//!
//! A converged law, a recovery, and a native delivery record their commit
//! under the native state directory. Each install puts a fresh publication
//! id and the lock inode in the ledger, then publishes `head` with the
//! SHA-256 of those bytes. A later process accepts a law only when the
//! directory sync succeeds, the head matches that ledger, the lock inode
//! still matches, and the marker is the committed bytes. A ledger without
//! that head is not a commit. A missing ledger is a first write. An empty,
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
    AtFlags, FileType, FlockOperation, Mode, OFlags, RenameFlags, fchmod, flock, fstat, fsync,
    mkdirat, open, openat, renameat_with, statat, unlinkat,
};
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
}

/// Records one committed case.
///
/// Returns false when the case is not a published law, the directory is not
/// private, or the record cannot be flushed. The caller then reports that
/// the case was not retained and does not keep the process slot.
pub(crate) fn note_committed(kind: &str, case: &str) -> bool {
    note_at(place(), kind, case)
}

fn note_at(place: Place, kind: &str, case: &str) -> bool {
    if !law(kind, case) {
        return false;
    }
    match place {
        Place::MemoryOnly => true,
        Place::Unavailable => false,
        Place::Dir(dir) => retain(&dir, kind, case),
    }
}

/// Reports whether a different published law of this kind is committed.
pub(crate) fn other_committed(kind: &str, case: &str) -> bool {
    if !token(kind) || !token(case) {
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
    observe(&dir, &lock, kind, case)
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

fn token(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z'))
        && value.len() <= 32
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn retain(dir: &Path, kind: &str, case: &str) -> bool {
    let Some(dir) = open_state(dir, true) else {
        return false;
    };
    let Some(lock) = lock_file(&dir, true) else {
        return false;
    };
    let name = format!("{kind}-{case}");
    if !sync_file(&dir) {
        return false;
    }
    match classify(&dir, &name) {
        MarkerKind::Foreign => false,
        seen => commit::commit_case(&dir, &lock, kind, case, seen),
    }
}

fn observe(dir: &File, lock: &File, kind: &str, case: &str) -> bool {
    let Some(entries) = committed_laws(dir, lock) else {
        return false;
    };
    laws(kind).iter().any(|found| {
        *found != case
            && entries
                .iter()
                .any(|entry| entry == &format!("{kind}-{found}"))
            && classify(dir, &format!("{kind}-{found}")) == MarkerKind::Committed
    })
}

fn synced_commit(dir: &File, lock: &File, kind: &str, case: &str) -> bool {
    let name = format!("{kind}-{case}");
    committed_laws(dir, lock).is_some_and(|entries| {
        entries.iter().any(|entry| entry == &name)
            && matches!(classify(dir, &name), MarkerKind::Committed)
    })
}

fn committed_laws(dir: &File, lock: &File) -> Option<Vec<String>> {
    if !sync_file(dir) {
        return None;
    }
    let LedgerRead::Present(bytes) = read_ledger(dir)? else {
        return None;
    };
    let parsed = head::parse(&bytes)?;
    if !head::matches_lock(lock, parsed.dev, parsed.ino) {
        return None;
    }
    if !lock_bound(dir, lock) || !head::head_matches(dir, &bytes) {
        return None;
    }
    Some(parsed.laws)
}

fn exclusive_create(dir: &File, name: &str) -> Option<File> {
    let fd = openat(
        dir,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )
    .ok()?;
    let file = File::from(fd);
    if fchmod(&file, Mode::from_raw_mode(0o600)).is_err() {
        let _ = unlink_if_same(dir, name, &file);
        return None;
    }
    let stat = fstat(&file).ok()?;
    if mode_bits(stat.st_mode) != 0o600 {
        let _ = unlink_if_same(dir, name, &file);
        return None;
    }
    Some(file)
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
        Err(_) => return MarkerKind::Foreign,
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
        return MarkerKind::Foreign;
    };
    let mut file = File::from(fd);
    let Ok(opened) = fstat(&file) else {
        return MarkerKind::Foreign;
    };
    if opened.st_dev != stat.st_dev
        || opened.st_ino != stat.st_ino
        || !private_file(&opened)
        || opened.st_size != MARKER.len() as i64
        || !sync_file(&file)
    {
        return MarkerKind::Foreign;
    }
    let mut buf = [0_u8; 10];
    match file.read(&mut buf) {
        Ok(10) if buf.as_slice() == MARKER => MarkerKind::Committed,
        Ok(10) if buf.as_slice() == PENDING => MarkerKind::Pending,
        _ => MarkerKind::Foreign,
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

fn open_state(path: &Path, create: bool) -> Option<File> {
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
    let parent = open_dir(parent_path(path))?;
    sync_file(&parent).then_some(())
}

fn create_state(path: &Path) -> Option<File> {
    let name = path.file_name()?;
    let parent_fd = ensure_dir(parent_path(path))?;
    mkdir_private(&parent_fd, name)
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
    mkdir_private(&parent_fd, name)
}

fn mkdir_private(parent: &File, name: &std::ffi::OsStr) -> Option<File> {
    let temp = temp_name();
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
        return None;
    }
    if fchmod(&file, Mode::from_raw_mode(0o700)).is_err() {
        remove_dir_if_same(parent, temp.as_str(), &opened);
        return None;
    }
    let created = fstat(&file).ok()?;
    if !same_inode(parent, temp.as_str(), &created) || !private_dir(&created) {
        remove_dir_if_same(parent, temp.as_str(), &created);
        return None;
    }
    if !sync_file(parent) {
        remove_dir_if_same(parent, temp.as_str(), &created);
        return None;
    }
    if !same_inode(parent, temp.as_str(), &created) || !private_dir_file(&file) {
        remove_dir_if_same(parent, temp.as_str(), &created);
        return None;
    }
    #[cfg(test)]
    replace_temp_dir(parent, temp.as_str());
    if !same_inode(parent, temp.as_str(), &created) || !private_dir_file(&file) {
        remove_dir_if_same(parent, temp.as_str(), &created);
        return None;
    }
    if renameat_with(parent, temp.as_str(), parent, name, RenameFlags::NOREPLACE).is_err() {
        remove_dir_if_same(parent, temp.as_str(), &created);
        let _ = sync_file(parent);
        return None;
    }
    #[cfg(test)]
    note_final_inode(parent, name, &created);
    if !same_inode(parent, name, &created) || !private_dir_file(&file) {
        discard_other(parent, name);
        let _ = sync_directory(parent);
        return None;
    }
    if !sync_directory(parent) {
        remove_dir_if_same(parent, name, &created);
        let _ = sync_file(parent);
        return None;
    }
    if !same_inode(parent, name, &created) || !private_dir_file(&file) {
        discard_other(parent, name);
        return None;
    }
    Some(file)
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

fn discard_other(parent: &File, name: &std::ffi::OsStr) {
    let aside = temp_name();
    let _ = renameat_with(parent, name, parent, aside.as_str(), RenameFlags::NOREPLACE);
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
    let aside = temp_name();
    if renameat_with(parent, temp, parent, aside.as_str(), RenameFlags::NOREPLACE).is_err() {
        return;
    }
    let _ = mkdirat(parent, temp, Mode::from_raw_mode(0o700));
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

fn lock_file(dir: &File, write: bool) -> Option<File> {
    let before = fstat(dir).ok()?;
    if !private_dir(&before) {
        return None;
    }
    let mut flags = OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    if write {
        flags |= OFlags::CREATE;
    }
    let fd = openat(dir, ".lock", flags, Mode::from_raw_mode(0o600)).ok()?;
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
    let after = fstat(dir).ok()?;
    let locked = fstat(&file).ok()?;
    let named = statat(dir, ".lock", AtFlags::SYMLINK_NOFOLLOW).ok()?;
    if after.st_dev != before.st_dev
        || after.st_ino != before.st_ino
        || !private_dir(&after)
        || locked.st_dev != named.st_dev
        || locked.st_ino != named.st_ino
        || !lock_ok(&locked)
    {
        return None;
    }
    Some(file)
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

fn lock_bound(dir: &File, lock: &File) -> bool {
    #[cfg(test)]
    detach_lock_for_test(dir);
    let Ok(opened) = fstat(lock) else {
        return false;
    };
    let Ok(named) = statat(dir, ".lock", AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    opened.st_dev == named.st_dev
        && opened.st_ino == named.st_ino
        && lock_ok(&opened)
        && lock_ok(&named)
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
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_POST_SYNC").is_some() {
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

fn plain_path(path: &Path) -> Option<PathBuf> {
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

#[path = "native_store_commit.rs"]
mod commit;

#[path = "native_store_head.rs"]
mod head;

#[cfg(test)]
#[path = "native_store_tests.rs"]
mod tests;
