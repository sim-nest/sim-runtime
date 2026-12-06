// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Durable committed cases for a later process.
//!
//! A converged law, a recovery, and a native delivery record their commit
//! under the native state directory. A later process accepts that commit
//! only when the directory sync succeeds, the ledger names the case, and
//! the marker file is the committed bytes. Those bytes become visible under
//! the case name only by renaming a new inode that has already been synced.
//! The ledger line is the single commit point, and it is written only after
//! that directory entry has been synced. A marker without the line is an
//! incomplete operation: a later native command does not report zero work,
//! and a later attempt of the same law can finish the line. Readers sync the
//! directory, the ledger, and the marker before accepting. The owner of the
//! private directory is the trusted writer. An early native case writes
//! nothing. Tests without
//! `SIM_WORLD_NATIVE_DIR` keep process memory. A production process with no
//! home directory does not report retention.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, RenameFlags, flock, fstat, fsync, mkdirat,
    open, openat, renameat_with, statat, unlinkat,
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
        seen => commit_case(&dir, &lock, kind, case, seen),
    }
}

fn observe(dir: &File, lock: &File, kind: &str, case: &str) -> bool {
    if !sync_file(dir) {
        return false;
    }
    let Some(entries) = read_ledger(lock) else {
        return false;
    };
    let found = laws(kind).iter().any(|found| {
        *found != case
            && entries
                .iter()
                .any(|entry| entry == &format!("{kind}-{found}"))
            && classify(dir, &format!("{kind}-{found}")) == MarkerKind::Committed
    });
    found && lock_bound(dir, lock)
}

fn synced_commit(dir: &File, lock: &File, kind: &str, case: &str) -> bool {
    if !sync_file(dir) || !sync_file(lock) {
        return false;
    }
    let name = format!("{kind}-{case}");
    let Some(entries) = read_ledger(lock) else {
        return false;
    };
    let accepted = entries.iter().any(|entry| entry == &name)
        && matches!(classify(dir, &name), MarkerKind::Committed);
    accepted && lock_bound(dir, lock)
}

fn commit_case(dir: &File, lock: &File, kind: &str, case: &str, seen: MarkerKind) -> bool {
    let name = format!("{kind}-{case}");
    if seen == MarkerKind::Committed {
        if !sync_directory(dir) {
            return false;
        }
    } else {
        let expected = classify(dir, &name);
        if !matches!(expected, MarkerKind::Absent | MarkerKind::Pending) {
            return synced_commit(dir, lock, kind, case);
        }
        if !publish_marker(dir, &name, expected) {
            return false;
        }
    }
    if synced_commit(dir, lock, kind, case) {
        return true;
    }
    let Some(prior) = lock_bytes(lock) else {
        return false;
    };
    if !write_ledger_line(lock, kind, case) || !sync_file(lock) {
        restore_lock(lock, &prior);
        return false;
    }
    if sync_directory(dir) && synced_commit(dir, lock, kind, case) {
        return true;
    }
    restore_lock(lock, &prior);
    false
}

fn publish_marker(dir: &File, name: &str, expected: MarkerKind) -> bool {
    let temp = temp_name();
    let Some(mut file) = exclusive_create(dir, &temp) else {
        return false;
    };
    if file.write_all(MARKER).is_err() || !sync_marker(&file) {
        let _ = unlink_if_same(dir, &temp, &file);
        let _ = sync_file(dir);
        return false;
    }
    if expected == MarkerKind::Pending && !unlink_pending(dir, name) {
        let _ = unlink_if_same(dir, &temp, &file);
        let _ = sync_file(dir);
        return false;
    }
    if renameat_with(dir, temp.as_str(), dir, name, RenameFlags::NOREPLACE).is_err() {
        let _ = unlink_if_same(dir, &temp, &file);
        let _ = sync_file(dir);
        return false;
    }
    sync_directory(dir)
}

fn exclusive_create(dir: &File, name: &str) -> Option<File> {
    let fd = openat(
        dir,
        name,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )
    .ok()?;
    Some(File::from(fd))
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

fn unlink_pending(dir: &File, name: &str) -> bool {
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let file = File::from(fd);
    pending_fd(&file) && unlink_if_same(dir, name, &file)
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
    if !sync_file(parent) {
        let _ = unlinkat(parent, temp.as_str(), AtFlags::REMOVEDIR);
        return None;
    }
    if renameat_with(parent, temp.as_str(), parent, name, RenameFlags::NOREPLACE).is_err() {
        let _ = unlinkat(parent, temp.as_str(), AtFlags::REMOVEDIR);
        let _ = sync_file(parent);
        return None;
    }
    if !sync_directory(parent) {
        return None;
    }
    let fd = openat(
        parent,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let file = File::from(fd);
    private_dir_file(&file).then_some(file)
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

fn read_ledger(lock: &File) -> Option<Vec<String>> {
    let bytes = lock_bytes(lock)?;
    parse_ledger(&bytes)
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

fn parse_ledger(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    if bytes.len() > LEDGER_LIMIT as usize || !bytes.ends_with(b"\n") {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut entries = Vec::new();
    for line in text.lines() {
        let (kind, case) = line.split_once('-')?;
        if !law(kind, case)
            || format!("{kind}-{case}") != line
            || entries.iter().any(|item| item == line)
        {
            return None;
        }
        entries.push(line.to_owned());
    }
    let mut sorted = entries.clone();
    sorted.sort();
    (sorted == entries).then_some(entries)
}

fn write_ledger_line(lock: &File, kind: &str, case: &str) -> bool {
    let Some(mut entries) = read_ledger(lock) else {
        return false;
    };
    let line = format!("{kind}-{case}");
    if !entries.iter().any(|entry| entry == &line) {
        entries.push(line);
        entries.sort();
    }
    store_ledger(lock, &entries)
}

fn store_ledger(lock: &File, entries: &[String]) -> bool {
    let mut bytes = Vec::new();
    for entry in entries {
        bytes.extend(entry.as_bytes());
        bytes.push(b'\n');
    }
    if bytes.len() > LEDGER_LIMIT as usize {
        return false;
    }
    let mut owned = lock.try_clone().ok();
    let Some(file) = owned.as_mut() else {
        return false;
    };
    file.seek(SeekFrom::Start(0)).is_ok()
        && file.write_all(&bytes).is_ok()
        && file.set_len(bytes.len() as u64).is_ok()
}

fn restore_lock(lock: &File, prior: &[u8]) {
    let mut owned = lock.try_clone().ok();
    let Some(file) = owned.as_mut() else {
        return;
    };
    if file.seek(SeekFrom::Start(0)).is_ok() && file.write_all(prior).is_ok() {
        let _ = file.set_len(prior.len() as u64);
        let _ = sync_file(file);
    }
}

#[cfg(test)]
#[path = "native_store_tests.rs"]
mod tests;
