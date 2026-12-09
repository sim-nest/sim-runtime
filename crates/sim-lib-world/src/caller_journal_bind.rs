// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The staged generation a journal head names.

use std::cell::{Cell, RefCell};

use rustix::fs::{FlockOperation, flock};
use sim_kernel::{Datum, Symbol};
use sim_lib_journal::{HostDirJournalBackend, Journal, JournalEntry, JournalObject};

pub(crate) enum Bound {
    Plain,
    Generation(String, String),
    Unreadable,
}

struct Seen {
    kind: String,
    case: String,
    bound: Bound,
}

thread_local! {
    static STAGED: Cell<Option<Staged>> = const { Cell::new(None) };
    static PUBLISHED: RefCell<Option<Staged>> = const { RefCell::new(None) };
    static SEEN: RefCell<Option<Seen>> = const { RefCell::new(None) };
    static OPEN_REPAIR: Cell<Option<u64>> = const { Cell::new(None) };
    static REQUIRE_EMPTY: Cell<bool> = const { Cell::new(false) };
    static SEAL_MISMATCH: Cell<bool> = const { Cell::new(false) };
    static SAW_MISMATCH: Cell<bool> = const { Cell::new(false) };
}

#[derive(Clone)]
struct Staged {
    kind: String,
    case: String,
    name: String,
    digest: String,
}

pub(crate) fn clear_staged() {
    STAGED.with(|cell| cell.set(None));
}

pub(crate) fn clear_published() {
    PUBLISHED.with(|cell| *cell.borrow_mut() = None);
}

pub(crate) fn published_is_current(root: &std::path::Path, kind: &str, case: &str) -> bool {
    let noted = PUBLISHED.with(|cell| cell.borrow().clone());
    match noted {
        Some(staged) if staged.kind != kind || staged.case != case => true,
        Some(staged) => matches!(
            bound_in(root, kind, case),
            Bound::Generation(name, digest) if name == staged.name && digest == staged.digest
        ),
        None => plain_head_names(root, kind, case),
    }
}

fn plain_head_names(root: &std::path::Path, kind: &str, case: &str) -> bool {
    #[cfg(test)]
    drop_plain_journal(root, kind, case);
    #[cfg(test)]
    if super::journal_claim::skip_plain_lookup() {
        return false;
    }
    if crate::converge::native_store::open_state(root, false).is_none() {
        return false;
    }
    let dir = super::operation_dir(root, kind, case, None);
    if !matches!(journal_directory(&dir), JournalDir::Ready) {
        return false;
    }
    let Some(journal) = super::open(&dir) else {
        return false;
    };
    let Some(actual) = payload_bytes(&journal) else {
        return false;
    };
    actual.as_slice() == super::identity(kind, case, None).as_slice()
}

#[cfg(test)]
fn drop_plain_journal(root: &std::path::Path, kind: &str, case: &str) {
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_PLAIN_JOURNAL").is_none() {
        return;
    }
    let dir = super::operation_dir(root, kind, case, None);
    let _ = std::fs::remove_dir_all(dir);
}

pub(super) fn note_verified_current(root: &std::path::Path, kind: &str, case: &str) -> bool {
    #[cfg(test)]
    super::journal_claim::drop_verified_journal(root, kind, case);
    let Some(verified) = crate::converge::native_store::verified_generation(root, kind, case)
    else {
        return false;
    };
    let Some((name, digest)) = verified else {
        #[cfg(test)]
        pause_before_record();
        return plain_head_names(root, kind, case);
    };
    pause_before_record();
    record_generation(kind, case, &name, &digest);
    true
}

pub(super) fn note_verified_generation(root: &std::path::Path, kind: &str, case: &str) -> bool {
    let Some(Some((name, digest))) =
        crate::converge::native_store::verified_generation(root, kind, case)
    else {
        return false;
    };
    pause_before_record();
    record_generation(kind, case, &name, &digest);
    true
}

fn record_generation(kind: &str, case: &str, name: &str, digest: &str) {
    PUBLISHED.with(|cell| {
        *cell.borrow_mut() = Some(Staged {
            kind: kind.to_owned(),
            case: case.to_owned(),
            name: name.to_owned(),
            digest: digest.to_owned(),
        });
    });
}

fn pause_before_record() {
    #[cfg(test)]
    super::journal_claim::pause_note();
}

pub(crate) fn note_open_repair(id: Option<u64>) {
    OPEN_REPAIR.with(|cell| cell.set(id));
    super::journal_claim::clear_owned_ready();
}

pub(super) fn open_repair() -> Option<u64> {
    OPEN_REPAIR.with(|cell| cell.get())
}

pub(crate) fn remember(kind: &str, case: &str, name: &str, digest: &str) {
    STAGED.with(|cell| {
        cell.set(Some(Staged {
            kind: kind.to_owned(),
            case: case.to_owned(),
            name: name.to_owned(),
            digest: digest.to_owned(),
        }));
    });
}

pub(super) fn staged_already_named(kind: &str, case: &str) -> bool {
    let Some((name, digest)) = peek(kind, case) else {
        return true;
    };
    matches!(
        binding(kind, case),
        Bound::Generation(found, seen) if found == name && seen == digest
    )
}

pub(super) enum Attempt {
    Published,
    LostAcknowledgement,
    MissingHead,
    Refused,
}

pub(super) fn clear_observed_mismatch() {
    SAW_MISMATCH.with(|cell| cell.set(false));
}

pub(super) fn commit_payload(
    journal: &Journal<HostDirJournalBackend>,
    root: &std::path::Path,
    kind: &str,
    case: &str,
    change: Option<&str>,
    intended: &[u8],
) -> Attempt {
    let mut require_empty = REQUIRE_EMPTY.with(|cell| cell.replace(false));
    #[cfg(test)]
    if require_empty {
        super::journal_claim::pause_empty();
    }
    let Ok(head) = journal.head() else {
        return Attempt::Refused;
    };
    // A mismatch read before this call is final once the head is gone.
    if SAW_MISMATCH.with(|cell| cell.get()) && head.is_none() {
        return Attempt::Refused;
    }
    // The unlocked empty read is the parent. A head that appears later is not.
    require_empty |= head.is_none();
    if require_empty && head.is_some() {
        return Attempt::Refused;
    }
    #[cfg(test)]
    if head.is_some() {
        super::journal_claim::arm_lost_head();
    }
    // One read decides. Bytes that do not match are final. Only a payload
    // this read could not see is the recoverable missing head.
    if head.is_some() {
        SEAL_MISMATCH.with(|cell| cell.set(true));
        let matched = names(journal, kind, case, change);
        SEAL_MISMATCH.with(|cell| cell.set(false));
        if !matched {
            return if SAW_MISMATCH.with(|cell| cell.get()) {
                Attempt::Refused
            } else {
                Attempt::MissingHead
            };
        }
    }
    if head.is_some() && staged_already_named(kind, case) && note_verified_current(root, kind, case)
    {
        return Attempt::Published;
    }
    if head.is_some()
        && peek(kind, case).is_none()
        && crate::converge::native_store::generation_unreadable(root, kind, case)
    {
        return Attempt::Refused;
    }
    if head.is_some() && peek(kind, case).is_none() && note_verified_generation(root, kind, case) {
        return Attempt::Published;
    }
    if fail_journal_append() {
        return Attempt::Refused;
    }
    #[cfg(test)]
    mark_publish_reached();
    #[cfg(test)]
    if require_empty {
        super::journal_claim::pause_absent();
    }
    let Some(stored) = hold_native(root, kind, case) else {
        return Attempt::Refused;
    };
    if !super::journal_claim::locked_open_matches(open_repair(), stored.open) {
        return Attempt::Refused;
    }
    let Ok(head) = journal.head() else {
        return Attempt::Refused;
    };
    // The empty observation is the expected parent. A rival head is not.
    if require_empty && head.is_some() {
        return Attempt::Refused;
    }
    // Pin refusal is precommit. The caller must not append again.
    if change.is_none() && head.is_none() && stored.done && !pin_done(root, kind, case, false) {
        return Attempt::Refused;
    }
    if change.is_none()
        && head.is_none()
        && !stored.done
        && super::journal_claim::owned_ready()
        && open_repair().is_none()
        && !pin_done(root, kind, case, true)
    {
        return Attempt::Refused;
    }
    let Ok(lease) = journal.acquire_lease() else {
        return Attempt::Refused;
    };
    let object = JournalObject::from_bytes(intended.to_vec());
    let expected = if require_empty { None } else { head.as_ref() };
    let (sequence, previous) = match expected {
        None => (0, None),
        Some(current) => {
            let Some(sequence) = current.sequence.checked_add(1) else {
                return Attempt::Refused;
            };
            (sequence, Some(current.entry.clone()))
        }
    };
    let entry = JournalEntry::new(
        sequence,
        previous,
        Symbol::qualified("world", "caller"),
        vec![object.id.clone()],
    );
    let committed = journal
        .publish(&lease, expected, vec![object], vec![entry])
        .is_ok();
    #[cfg(test)]
    if matches!(stored.hold, NativeHold::State(_)) {
        super::journal_claim::pause_state();
    }
    // The held file keeps the publication flock until this drop.
    // Reading it is what stops the lock fd from looking unused.
    match &stored.hold {
        NativeHold::Lock(lock, dir) => {
            let _ = (lock, dir);
        }
        NativeHold::State(file) => {
            let _ = file;
        }
    }
    drop(stored);
    if !committed {
        return Attempt::Refused;
    }
    // The installed head owns the staged generation. A lost
    // acknowledgement still names that same publication.
    note_staged(kind, case);
    if lost_acknowledgement() {
        Attempt::LostAcknowledgement
    } else {
        Attempt::Published
    }
}

pub(super) fn intended_payload(kind: &str, case: &str, change: Option<&str>) -> Vec<u8> {
    let mut bytes = super::identity(kind, case, change);
    if let Some((name, digest)) = peek(kind, case) {
        extend_generation(&mut bytes, &name, &digest);
    }
    bytes
}

pub(super) fn head_matches(journal: &Journal<HostDirJournalBackend>, expected: &[u8]) -> bool {
    payload_bytes(journal).is_some_and(|actual| actual.as_slice() == expected)
}

fn note_staged(kind: &str, case: &str) {
    let Some(staged) = take_match(kind, case) else {
        return;
    };
    PUBLISHED.with(|cell| *cell.borrow_mut() = Some(staged));
}

/// Appends the original payload once when the head is missing.
///
/// A pin refusal and a second missing head do not append. A durable
/// commit that loses its acknowledgement resolves against `intended`.
pub(super) fn append_missing(
    dir: &std::path::Path,
    root: &std::path::Path,
    kind: &str,
    case: &str,
    change: Option<&str>,
    intended: &[u8],
) -> bool {
    let Some(journal) = super::open(dir) else {
        return false;
    };
    if !matches!(journal.head(), Ok(None)) {
        return false;
    }
    REQUIRE_EMPTY.with(|cell| cell.set(true));
    match commit_payload(&journal, root, kind, case, change, intended) {
        Attempt::Published => true,
        Attempt::LostAcknowledgement => {
            super::open(dir).is_some_and(|seen| head_matches(&seen, intended))
        }
        Attempt::MissingHead | Attempt::Refused => false,
    }
}

fn extend_generation(bytes: &mut Vec<u8>, name: &str, digest: &str) {
    bytes.push(b'\n');
    bytes.extend(name.as_bytes());
    bytes.push(b'\n');
    bytes.extend(digest.as_bytes());
}

enum NativeHold {
    Lock(std::fs::File, std::fs::File),
    State(std::fs::File),
}

struct Stored {
    hold: NativeHold,
    done: bool,
    open: Option<u64>,
}

fn hold_native(root: &std::path::Path, kind: &str, case: &str) -> Option<Stored> {
    let dir = super::super::native_store::open_state(root, false)?;
    match lock_lookup(&dir) {
        LockLookup::Absent => {
            #[cfg(test)]
            super::journal_claim::pause_absent();
            flock(&dir, FlockOperation::LockExclusive).ok()?;
            // The record parser classifies under this flock. A
            // remembered id is not that classification.
            let (blocks, done, open) =
                super::super::native_store::unlocked_blocks(&dir, kind, case, true, false);
            if blocks {
                None
            } else {
                #[cfg(test)]
                super::journal_claim::pause_state();
                Some(Stored {
                    hold: NativeHold::State(dir),
                    done,
                    open,
                })
            }
        }
        LockLookup::Present => {
            let lock = super::super::native_store::lock_file(&dir, true)?;
            flock(&dir, FlockOperation::LockExclusive).ok()?;
            let (blocks, done, open) = super::super::native_store::unlocked_blocks(
                &dir,
                kind,
                case,
                false,
                open_repair().is_some(),
            );
            if blocks {
                None
            } else {
                Some(Stored {
                    hold: NativeHold::Lock(lock, dir),
                    done,
                    open,
                })
            }
        }
        LockLookup::Failed => None,
    }
}

enum LockLookup {
    Present,
    Absent,
    Failed,
}

fn lock_lookup(dir: &std::fs::File) -> LockLookup {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_LOCK_LOOKUP").is_some() {
        return LockLookup::Failed;
    }
    match rustix::fs::statat(dir, ".lock", rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => LockLookup::Present,
        Err(rustix::io::Errno::NOENT) => LockLookup::Absent,
        Err(_) => LockLookup::Failed,
    }
}

#[cfg(test)]
fn mark_publish_reached() {
    if std::env::var_os("SIM_WORLD_NATIVE_MARK_PUBLISH").is_none() {
        return;
    }
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    let _ = std::fs::write(std::path::Path::new(&root).join("publish-entered"), b"1\n");
}

fn pin_done(root: &std::path::Path, kind: &str, case: &str, absent: bool) -> bool {
    let Some(dir) = super::super::native_store::open_state(root, false) else {
        return false;
    };
    super::super::native_store::pin_done(&dir, kind, case, absent)
}

#[cfg(test)]
pub(super) fn drop_owned_journal(dir: &std::path::Path) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_JOURNAL").is_none()
        || ONCE.swap(true, Ordering::Relaxed)
    {
        return;
    }
    let _ = std::fs::remove_dir_all(dir);
}

fn fail_journal_append() -> bool {
    #[cfg(test)]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static ONCE: AtomicBool = AtomicBool::new(false);
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_JOURNAL_APPEND").is_some()
            && !ONCE.swap(true, Ordering::Relaxed)
    }
    #[cfg(not(test))]
    {
        false
    }
}

fn lost_acknowledgement() -> bool {
    #[cfg(test)]
    {
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        std::env::var_os("SIM_WORLD_NATIVE_LOSE_JOURNAL_ACK").is_some()
            && !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(test))]
    {
        false
    }
}

pub(super) fn names(
    journal: &Journal<HostDirJournalBackend>,
    kind: &str,
    case: &str,
    change: Option<&str>,
) -> bool {
    #[cfg(test)]
    if change.is_none() {
        super::journal_claim::drop_named_journal(kind, case);
    }
    let Some(actual) = payload_bytes(journal) else {
        return false;
    };
    let expected = super::identity(kind, case, change);
    let generation = super::journal_claim::generation_suffix(&actual, &expected);
    let matched = actual.as_slice() == expected.as_slice() || generation.is_some();
    if matched && change.is_none() {
        note_seen(kind, case, generation);
    }
    if !matched {
        SAW_MISMATCH.with(|cell| cell.set(true));
        if SEAL_MISMATCH.with(|cell| cell.get()) {
            super::journal_claim::drop_observed_mismatch(kind, case);
        }
        #[cfg(test)]
        if !SEAL_MISMATCH.with(|cell| cell.get()) {
            super::journal_claim::drop_owned_mismatch(kind, case);
        }
    }
    matched
}

pub(crate) fn binding(kind: &str, case: &str) -> Bound {
    match read_bound(kind, case) {
        Bound::Unreadable => remembered(kind, case),
        other => other,
    }
}

pub(crate) fn bound_in(root: &std::path::Path, kind: &str, case: &str) -> Bound {
    read_root(root, kind, case)
}

fn read_bound(kind: &str, case: &str) -> Bound {
    let super::Bind::Directory(root) = super::bind() else {
        return Bound::Plain;
    };
    read_root(&root, kind, case)
}

fn read_root(root: &std::path::Path, kind: &str, case: &str) -> Bound {
    if crate::converge::native_store::open_state(root, false).is_none() {
        return Bound::Unreadable;
    }
    let dir = super::operation_dir(root, kind, case, None);
    match journal_directory(&dir) {
        JournalDir::Ready => {}
        JournalDir::Missing => return Bound::Plain,
        JournalDir::Unreadable => return Bound::Unreadable,
    }
    let Some(journal) = super::open(&dir) else {
        return Bound::Unreadable;
    };
    let Some(actual) = payload_bytes(&journal) else {
        return Bound::Unreadable;
    };
    let expected = super::identity(kind, case, None);
    let generation = super::journal_claim::generation_suffix(&actual, &expected);
    if actual.as_slice() != expected.as_slice() && generation.is_none() {
        return Bound::Unreadable;
    }
    note_seen(kind, case, generation.clone());
    match generation {
        Some((name, digest)) => Bound::Generation(name, digest),
        None => Bound::Plain,
    }
}

enum JournalDir {
    Ready,
    Missing,
    Unreadable,
}

fn journal_directory(dir: &std::path::Path) -> JournalDir {
    match bound_metadata(dir) {
        Ok(meta) if meta.is_dir() => JournalDir::Ready,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => JournalDir::Missing,
        _ => JournalDir::Unreadable,
    }
}

fn bound_metadata(dir: &std::path::Path) -> std::io::Result<std::fs::Metadata> {
    let meta = std::fs::metadata(dir)?;
    #[cfg(test)]
    if meta.is_dir() && std::env::var_os("SIM_WORLD_NATIVE_FAIL_BOUND_STAT").is_some() {
        return Err(std::io::Error::other("bound stat"));
    }
    Ok(meta)
}

fn note_seen(kind: &str, case: &str, generation: Option<(String, String)>) {
    let bound = match generation {
        Some((name, digest)) => Bound::Generation(name, digest),
        None => Bound::Plain,
    };
    SEEN.with(|cell| {
        *cell.borrow_mut() = Some(Seen {
            kind: kind.to_owned(),
            case: case.to_owned(),
            bound,
        });
    });
}

fn remembered(kind: &str, case: &str) -> Bound {
    SEEN.with(|cell| {
        let seen = cell.borrow();
        match seen.as_ref() {
            Some(seen) if seen.kind == kind && seen.case == case => match &seen.bound {
                Bound::Plain => Bound::Plain,
                Bound::Generation(name, digest) => Bound::Generation(name.clone(), digest.clone()),
                Bound::Unreadable => Bound::Unreadable,
            },
            _ => Bound::Unreadable,
        }
    })
}

fn peek(kind: &str, case: &str) -> Option<(String, String)> {
    STAGED.with(|cell| {
        let staged = cell.take();
        let found = match &staged {
            Some(found) if found.kind == kind && found.case == case => {
                Some((found.name.clone(), found.digest.clone()))
            }
            _ => None,
        };
        cell.set(staged);
        found
    })
}

fn take_match(kind: &str, case: &str) -> Option<Staged> {
    STAGED.with(|cell| {
        let staged = cell.take();
        match staged {
            Some(found) if found.kind == kind && found.case == case => Some(found),
            other => {
                cell.set(other);
                None
            }
        }
    })
}

fn payload_bytes(journal: &Journal<HostDirJournalBackend>) -> Option<Vec<u8>> {
    #[cfg(test)]
    if drop_later_snapshot() {
        return None;
    }
    let snapshot = journal.verified_snapshot().ok()?;
    let entries = snapshot.entries();
    let entry = entries.last()?;
    if entry.kind.as_qualified_str() != "world/caller" || entry.payloads.len() != 1 {
        return None;
    }
    let datum = snapshot.datum(&entry.payloads[0])?;
    exact_bytes(datum).map(<[u8]>::to_vec)
}

fn exact_bytes(datum: &Datum) -> Option<&[u8]> {
    let Datum::Node { tag, fields } = datum else {
        return None;
    };
    if tag.as_qualified_str() != "journal/exact-bytes-v1" || fields.len() != 1 {
        return None;
    }
    match &fields[0].1 {
        Datum::Bytes(bytes) => Some(bytes),
        _ => None,
    }
}

#[cfg(test)]
fn drop_later_snapshot() -> bool {
    use std::sync::atomic::{AtomicU8, Ordering};
    static SEEN: AtomicU8 = AtomicU8::new(0);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_LATER_SNAPSHOT").is_some()
        && SEEN.fetch_add(1, Ordering::Relaxed) == 1
}
