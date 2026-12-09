// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Distinguish a missing law journal from a journal that cannot be read.
//!
//! A snapshot error is not evidence that the law was never published.
//! Repair tracking refuses that call instead of treating it as a first
//! install.

use std::cell::Cell;

pub(crate) enum JournalState {
    Owned,
    Absent,
    Empty,
    Unreadable,
}

pub(crate) fn journal_state(kind: &str, case: &str) -> JournalState {
    #[cfg(test)]
    drop_second_journal(kind, case);
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SECOND_JOURNAL").is_some() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        if CALLS.fetch_add(1, Ordering::Relaxed) > 0 {
            return JournalState::Unreadable;
        }
    }
    let root = match super::bind() {
        super::Bind::Directory(root) => root,
        super::Bind::Memory | super::Bind::Unavailable => return JournalState::Absent,
    };
    if !super::operation_name(kind, case, None) {
        return JournalState::Absent;
    }
    let dir = super::operation_dir(&root, kind, case, None);
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_JOURNAL_STAT").is_some() {
        return JournalState::Unreadable;
    }
    match std::fs::metadata(&dir) {
        Ok(meta) if meta.is_dir() => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return JournalState::Absent,
        _ => return JournalState::Unreadable,
    }
    let Some(journal) = super::open(&dir) else {
        return JournalState::Unreadable;
    };
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_JOURNAL_SNAPSHOT").is_some() {
        return JournalState::Unreadable;
    }
    let Ok(snapshot) = journal.verified_snapshot() else {
        return JournalState::Unreadable;
    };
    let entries = snapshot.entries();
    // An empty snapshot is a directory that exists and has no head. The
    // parent of a change-scoped journal has this shape. It is not a missing
    // directory: a later repair records open before it publishes. A
    // generation this operation staged is the same head. A rival payload
    // is not, and it refuses below.
    if entries.is_empty() {
        return JournalState::Empty;
    }
    let entry = &entries[entries.len() - 1];
    if entry.kind.as_qualified_str() != "world/caller" || entry.payloads.len() != 1 {
        return JournalState::Unreadable;
    }
    if super::bind::names(&journal, kind, case, None) {
        CARRIED_OWNED.with(|cell| cell.set(true));
        JournalState::Owned
    } else {
        JournalState::Unreadable
    }
}

thread_local! {
    static OWNED_READY: Cell<bool> = const { Cell::new(false) };
    static CARRIED_OWNED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn clear_carried_owned() {
    CARRIED_OWNED.with(|cell| cell.set(false));
}

fn carried_owned() -> bool {
    CARRIED_OWNED.with(|cell| cell.get())
}

pub(super) fn clear_owned_ready() {
    OWNED_READY.with(|cell| cell.set(false));
}

/// Remembers that preparation already owned this journal.
///
/// A first install has no carried ownership and may publish directly.
/// A later absent, empty, or unreadable sample of that owned journal
/// records open before the append.
pub(crate) fn note_owned_journal(ready: bool, kind: &str, case: &str) {
    let owned = ready
        && match journal_state(kind, case) {
            JournalState::Owned => true,
            JournalState::Unreadable | JournalState::Absent | JournalState::Empty => {
                carried_owned()
            }
        };
    OWNED_READY.with(|cell| cell.set(owned));
}

#[cfg(test)]
fn drop_second_journal(kind: &str, case: &str) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_SECOND_JOURNAL").is_none()
        || CALLS.fetch_add(1, Ordering::Relaxed) == 0
    {
        return;
    }
    let super::Bind::Directory(root) = super::bind() else {
        return;
    };
    let _ = std::fs::remove_dir_all(super::operation_dir(&root, kind, case, None));
}

#[cfg(test)]
pub(super) fn drop_verified_journal(root: &std::path::Path, kind: &str, case: &str) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_VERIFIED_JOURNAL").is_none()
        || ONCE.swap(true, Ordering::Relaxed)
    {
        return;
    }
    let _ = std::fs::remove_dir_all(super::operation_dir(root, kind, case, None));
}

pub(super) fn owned_ready() -> bool {
    OWNED_READY.with(|cell| cell.get())
}

/// The first plain lookup of a lost-head retry is not the publication.
#[cfg(test)]
pub(super) fn skip_plain_lookup() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_LOSE_PLAIN_HEAD").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

#[cfg(test)]
thread_local! {
    static LOSE_AFTER_HEAD: Cell<bool> = const { Cell::new(false) };
}

/// Arms the next plain payload read to remove the journal.
#[cfg(test)]
pub(super) fn arm_lost_head() {
    if std::env::var_os("SIM_WORLD_NATIVE_LOSE_PLAIN_HEAD").is_some() {
        LOSE_AFTER_HEAD.with(|cell| cell.set(true));
    }
}

/// Removes the plain journal after the writer has already seen its head.
#[cfg(test)]
pub(super) fn drop_named_journal(kind: &str, case: &str) {
    if !LOSE_AFTER_HEAD.with(|cell| cell.replace(false)) {
        return;
    }
    let super::Bind::Directory(root) = super::bind() else {
        return;
    };
    let _ = std::fs::remove_dir_all(super::operation_dir(&root, kind, case, None));
}

#[cfg(test)]
pub(super) fn pause_note() {
    if std::env::var_os("SIM_WORLD_NATIVE_PAUSE_NOTE").is_none() {
        return;
    }
    let Some(root) = std::env::var_os("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    static TICKET: AtomicUsize = AtomicUsize::new(0);
    let ticket = TICKET.fetch_add(1, Ordering::SeqCst);
    let root = std::path::PathBuf::from(root);
    let _ = std::fs::write(root.join(format!("note-arrived-{ticket}")), b"1\n");
    let started = std::time::Instant::now();
    loop {
        let release = std::fs::read_to_string(root.join("note-release"))
            .ok()
            .and_then(|text| text.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let named = root.join(format!("note-release-{ticket}")).exists();
        if release > ticket || named {
            break;
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            panic!("note release timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
pub(super) fn pause_state() {
    if std::env::var_os("SIM_WORLD_NATIVE_PAUSE_HELD").is_none() {
        return;
    }
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    static TICKET: AtomicUsize = AtomicUsize::new(0);
    let ticket = TICKET.fetch_add(1, Ordering::SeqCst);
    let root = std::path::PathBuf::from(root);
    let _ = std::fs::write(root.join(format!("held-arrived-{ticket}")), b"1\n");
    let started = std::time::Instant::now();
    loop {
        if root.join(format!("held-release-{ticket}")).exists() {
            break;
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            panic!("held release timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
pub(super) fn pause_absent() {
    if std::env::var_os("SIM_WORLD_NATIVE_PAUSE_ABSENT").is_none() {
        return;
    }
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let _ = std::fs::write(root.join("absent-arrived"), b"1\n");
    let started = std::time::Instant::now();
    loop {
        if root.join("absent-release").exists() {
            break;
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            panic!("absent release timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let _ = std::fs::write(root.join("absent-blocking"), b"1\n");
}

/// The locked classification agrees with the id prepared before the lock.
pub(super) fn locked_open_matches(prepared: Option<u64>, classified: Option<u64>) -> bool {
    let same = prepared.is_none_or(|id| classified == Some(id));
    #[cfg(test)]
    if same && prepared.is_some() {
        mark_locked_open();
    }
    same
}

#[cfg(test)]
fn mark_locked_open() {
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    let _ = std::fs::write(
        std::path::Path::new(&root).join("locked-open-matched"),
        b"1\n",
    );
}

/// Removes a journal after its payload was read and did not match.
pub(super) fn drop_observed_mismatch(kind: &str, case: &str) {
    #[cfg(test)]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static ONCE: AtomicBool = AtomicBool::new(false);
        if std::env::var_os("SIM_WORLD_NATIVE_DROP_MISMATCH").is_none()
            || ONCE.swap(true, Ordering::Relaxed)
        {
            return;
        }
        let super::Bind::Directory(root) = super::bind() else {
            return;
        };
        let dir = super::operation_dir(&root, kind, case, None);
        let _ = std::fs::remove_dir_all(&dir);
        if !dir.exists() {
            let _ = std::fs::write(root.join("mismatch-removed"), b"1\n");
        }
    }
    #[cfg(not(test))]
    {
        let _ = (kind, case);
    }
}

/// Removes a mismatch after ownership saw it and before publication.
#[cfg(test)]
pub(super) fn drop_owned_mismatch(kind: &str, case: &str) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_OWNED_MISMATCH").is_none()
        || ONCE.swap(true, Ordering::Relaxed)
    {
        return;
    }
    let super::Bind::Directory(root) = super::bind() else {
        return;
    };
    let _ = std::fs::remove_dir_all(super::operation_dir(&root, kind, case, None));
}

#[cfg(test)]
pub(super) fn pause_empty() {
    if std::env::var_os("SIM_WORLD_NATIVE_PAUSE_EMPTY").is_none() {
        return;
    }
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let _ = std::fs::write(root.join("empty-arrived"), b"1\n");
    let started = std::time::Instant::now();
    loop {
        if root.join("empty-release").exists() {
            break;
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            panic!("empty release timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(super) fn generation_suffix(payload: &[u8], identity: &[u8]) -> Option<(String, String)> {
    let rest = payload.strip_prefix(identity)?.strip_prefix(b"\n")?;
    let split = rest.iter().position(|byte| *byte == b'\n')?;
    let name = std::str::from_utf8(&rest[..split]).ok()?;
    let digest = std::str::from_utf8(&rest[split + 1..]).ok()?;
    (generation_name(name) && digest_hex(digest)).then(|| (name.to_owned(), digest.to_owned()))
}

fn generation_name(name: &str) -> bool {
    let mut parts = name.split('.');
    parts.next() == Some("")
        && parts.next() == Some("n")
        && digit_part(parts.next())
        && digit_part(parts.next())
        && parts.next().is_none()
}

fn digit_part(part: Option<&str>) -> bool {
    part.is_some_and(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn digest_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}
