// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The staged generation a journal head names.

use std::cell::Cell;

use rustix::fs::{FlockOperation, flock};
use sim_kernel::{Datum, Symbol};
use sim_lib_journal::{HostDirJournalBackend, Journal, JournalEntry, JournalHead, JournalObject};

use super::super::native_store::{self, GenerationCheck, PublicationRecord};

#[cfg(test)]
pub(crate) enum Bound {
    Plain,
    Generation(String, String),
    Unreadable,
    Mismatch,
}

thread_local! {
    static STAGED: Cell<Option<Staged>> = const { Cell::new(None) };
}

pub(crate) struct Staged {
    kind: String,
    case: String,
    pub(super) binding: (String, String),
    file: std::fs::File,
}

pub(crate) fn clear_staged() {
    STAGED.with(|cell| cell.set(None));
}

#[cfg(test)]
fn before_plain_recheck(root: &std::path::Path, kind: &str, case: &str) {
    drop_plain_journal(root, kind, case);
    if super::journal_claim::skip_plain_lookup() {
        super::journal_claim::arm_lost_head();
        super::journal_claim::drop_named_journal(kind, case);
    }
}

#[cfg(test)]
pub(super) fn drop_plain_journal(root: &std::path::Path, kind: &str, case: &str) {
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_PLAIN_JOURNAL").is_none() {
        return;
    }
    let dir = super::operation_dir(root, kind, case, None);
    let _ = std::fs::remove_dir_all(dir);
}

fn pause_before_record() {
    #[cfg(test)]
    super::journal_claim::pause_note();
}

pub(crate) fn remember(kind: &str, case: &str, saved: (String, std::fs::File), digest: &str) {
    STAGED.with(|cell| {
        cell.set(Some(Staged {
            kind: kind.to_owned(),
            case: case.to_owned(),
            binding: (saved.0, digest.to_owned()),
            file: saved.1,
        }));
    });
}

impl Staged {
    /// This writer lost its predecessor before submitting the stage. Preserve
    /// any name found in the selected key's history, including older entries.
    pub(super) fn retire_unpublished(&self, call: &super::Operation<'_>) {
        let Some(dir) = call.open_root() else {
            return;
        };
        if flock(&dir, FlockOperation::NonBlockingLockExclusive).is_err()
            || call.open_root().is_none()
        {
            return;
        }
        let path = call.directory();
        if !matches!(journal_directory(&path), JournalDir::Ready) {
            return;
        }
        let Some(snapshot) =
            super::open(&path).and_then(|journal| journal.verified_snapshot().ok())
        else {
            return;
        };
        let identity = super::identity(call.kind, call.case, call.change);
        let unreferenced = snapshot.entries().iter().all(|entry| {
            entry_payload(&snapshot, entry).is_some_and(|bytes| {
                bytes == identity
                    || super::journal_claim::generation_suffix(bytes, &identity)
                        .is_some_and(|(name, _)| name != self.binding.0)
            })
        });
        if unreferenced && native_store::unlink_if_same(&dir, &self.binding.0, &self.file) {
            let _ = dir.sync_all();
        }
    }
}

pub(super) enum Attempt {
    Published(Observation),
    MissingHead,
    ChangedParent,
    Refused,
}

/// The snapshot taken during admission supplies the only CAS predecessor.
/// Reopening under the storage locks can invalidate it or recognize the
/// already selected publication.
pub(super) fn commit_payload(
    call: &super::operation::Operation<'_>,
    parent: &Observation,
    stage: Option<&(String, String)>,
    settlement: Option<&mut native_store::Settlement>,
    owned_parent: bool,
) -> Attempt {
    let (kind, case, change) = (call.kind, call.case, call.change);
    let open = settlement
        .as_deref()
        .and_then(native_store::Settlement::open_id);
    let existing = matches!(parent, Observation::Owned(_, binding)
        if stage.is_none() || stage == binding.as_ref());
    if existing {
        #[cfg(test)]
        super::journal_claim::drop_verified_journal(&call.root, kind, case);
        pause_before_record();
        #[cfg(test)]
        if matches!(parent, Observation::Owned(_, None)) {
            before_plain_recheck(&call.root, kind, case);
        }
    }
    #[cfg(test)]
    if parent.no_head() {
        super::journal_claim::pause_empty();
        super::journal_claim::pause_absent();
    }
    #[cfg(test)]
    mark_publish_reached();
    let Some(stored) = hold_native(call, open.is_some()) else {
        return Attempt::Refused;
    };
    let (classified, prior_done) = match stored.record {
        PublicationRecord::Blocked => return Attempt::Refused,
        PublicationRecord::Open { id, .. } => (Some(id), None),
        PublicationRecord::Done(id) => (None, Some(id)),
        PublicationRecord::Absent => (None, None),
    };
    if !super::journal_claim::locked_open_matches(open, classified) {
        return Attempt::Refused;
    }
    let current = call.observe();
    let pinned_open = matches!(stored.record, PublicationRecord::Open { pinned: true, .. });
    // The interrupted repair owns only this existing publication. Its pin
    // grants neither missing-head recovery nor a replacement append.
    if pinned_open && (!existing || current != *parent) {
        return Attempt::Refused;
    }
    if parent.lost_plain(&current, stage) {
        return Attempt::MissingHead;
    }
    if !parent.same_parent(&current) {
        return if matches!(current, Observation::Owned(..)) {
            Attempt::ChangedParent
        } else {
            Attempt::Refused
        };
    }
    if existing && let Observation::Owned(_, binding) = parent {
        let verified = match binding {
            None => GenerationCheck::Current,
            Some((name, digest)) => stored
                .lock
                .as_ref()
                .map_or(GenerationCheck::Unverified, |lock| {
                    native_store::staged_bound(&stored.dir, lock, kind, case, name, digest)
                }),
        };
        match verified {
            GenerationCheck::Current => {
                return if call.sync_journal() {
                    Attempt::Published(current)
                } else {
                    Attempt::Refused
                };
            }
            GenerationCheck::Stale if stage.is_none() => {}
            _ => return Attempt::Refused,
        }
    }
    if pinned_open || fail_journal_append() {
        return Attempt::Refused;
    }
    if let Some((name, digest)) = stage
        && !stored.lock.as_ref().is_some_and(|lock| {
            matches!(
                native_store::staged_bound(&stored.dir, lock, kind, case, name, digest),
                GenerationCheck::Current
            )
        })
    {
        return Attempt::Refused;
    }
    let Some(journal) = super::open(&call.directory()) else {
        return Attempt::Refused;
    };
    // First publication and admitted missing-head recovery pin settlement
    // before acquiring a lease. A refused pin never enters recovery.
    if change.is_none()
        && parent.no_head()
        && open.is_none()
        && !native_store::pin_done(
            &stored.dir,
            kind,
            case,
            prior_done,
            settlement,
            owned_parent,
        )
    {
        return Attempt::Refused;
    }
    let publication = append(call, journal, parent, stage);
    #[cfg(test)]
    if stored.lock.is_none() && matches!(publication, Attempt::Published(_)) {
        super::journal_claim::pause_state();
    }
    publication
}

fn append(
    call: &super::operation::Operation<'_>,
    journal: Journal<HostDirJournalBackend>,
    parent: &Observation,
    stage: Option<&(String, String)>,
) -> Attempt {
    let Ok(lease) = journal.acquire_lease() else {
        return Attempt::Refused;
    };
    let expected = match parent {
        Observation::Owned(head, _) => Some(head),
        Observation::Absent | Observation::Empty => None,
        _ => return Attempt::Refused,
    };
    let (sequence, previous) = match expected {
        None => (0, None),
        Some(head) => {
            let Some(sequence) = head.sequence.checked_add(1) else {
                return Attempt::Refused;
            };
            (sequence, Some(head.entry.clone()))
        }
    };
    let object =
        JournalObject::from_bytes(intended_payload(call.kind, call.case, call.change, stage));
    let entry = JournalEntry::new(
        sequence,
        previous,
        Symbol::qualified("world", "caller"),
        vec![object.id.clone()],
    );
    let head = JournalHead {
        sequence,
        entry: entry.id.clone(),
    };
    let published = journal.publish(&lease, expected, vec![object], vec![entry]);
    let publication = Observation::Owned(head.clone(), stage.cloned());
    match published {
        Ok(actual) if actual == head && !lost_acknowledgement() => {}
        Ok(actual) if actual != head => return Attempt::Refused,
        Ok(_)
        | Err(
            sim_lib_journal::JournalError::Backend(_)
            | sim_lib_journal::JournalError::InjectedCrash(_),
        ) => {
            if call.observe() != publication {
                return Attempt::Refused;
            }
        }
        Err(_) => return Attempt::Refused,
    }
    if !call.sync_journal() {
        return Attempt::Refused;
    }
    Attempt::Published(publication)
}

fn intended_payload(
    kind: &str,
    case: &str,
    change: Option<&str>,
    stage: Option<&(String, String)>,
) -> Vec<u8> {
    let mut bytes = super::identity(kind, case, change);
    if let Some((name, digest)) = stage {
        extend_generation(&mut bytes, name, digest);
    }
    bytes
}

fn extend_generation(bytes: &mut Vec<u8>, name: &str, digest: &str) {
    bytes.push(b'\n');
    bytes.extend(name.as_bytes());
    bytes.push(b'\n');
    bytes.extend(digest.as_bytes());
}

struct Stored {
    dir: std::fs::File,
    lock: Option<std::fs::File>,
    record: native_store::PublicationRecord,
}

fn hold_native(call: &super::operation::Operation<'_>, prepared_open: bool) -> Option<Stored> {
    let (kind, case) = (call.kind, call.case);
    let dir = call.open_root()?;
    match lock_lookup(&dir) {
        LockLookup::Absent => {
            #[cfg(test)]
            super::journal_claim::pause_absent();
            flock(&dir, FlockOperation::LockExclusive).ok()?;
            if !matches!(lock_lookup(&dir), LockLookup::Absent) {
                return None;
            }
            // The record parser classifies under this flock. A
            // remembered id is not that classification.
            let record = native_store::publication_record(&dir, kind, case, true, false);
            if matches!(record, native_store::PublicationRecord::Blocked) {
                return None;
            }
            #[cfg(test)]
            super::journal_claim::pause_state();
            Some(Stored {
                dir,
                lock: None,
                record,
            })
        }
        LockLookup::Present => {
            let lock = super::super::native_store::lock_file(&dir, true)?;
            flock(&dir, FlockOperation::LockExclusive).ok()?;
            if !native_store::lock_bound(&dir, &lock) {
                return None;
            }
            let record = native_store::publication_record(&dir, kind, case, false, prepared_open);
            Some(Stored {
                dir,
                lock: Some(lock),
                record,
            })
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Observation {
    Absent,
    Empty,
    Owned(JournalHead, Option<(String, String)>),
    Mismatch,
    Unreadable,
}

impl Observation {
    pub(crate) fn no_head(&self) -> bool {
        matches!(self, Self::Empty | Self::Absent)
    }

    pub(super) fn lost_plain(&self, current: &Self, stage: Option<&(String, String)>) -> bool {
        matches!(self, Self::Owned(_, None)) && stage.is_none() && current.no_head()
    }

    pub(super) fn same_parent(&self, current: &Self) -> bool {
        match self {
            Self::Owned(..) => self == current,
            Self::Empty => matches!(current, Self::Empty),
            Self::Absent => current.no_head(),
            Self::Mismatch | Self::Unreadable => false,
        }
    }
}

pub(super) fn observe_directory(
    dir: &std::path::Path,
    kind: &str,
    case: &str,
    change: Option<&str>,
) -> Observation {
    match journal_directory(dir) {
        JournalDir::Missing => Observation::Absent,
        JournalDir::Unreadable => Observation::Unreadable,
        JournalDir::Ready => super::open(dir).map_or(Observation::Unreadable, |journal| {
            observe(&journal, kind, case, change)
        }),
    }
}

pub(super) fn observe(
    journal: &Journal<HostDirJournalBackend>,
    kind: &str,
    case: &str,
    change: Option<&str>,
) -> Observation {
    #[cfg(test)]
    if drop_later_snapshot() || std::env::var_os("SIM_WORLD_NATIVE_FAIL_JOURNAL_SNAPSHOT").is_some()
    {
        return Observation::Unreadable;
    }
    let Ok(snapshot) = journal.verified_snapshot() else {
        return Observation::Unreadable;
    };
    let Some(head) = snapshot.head() else {
        return Observation::Empty;
    };
    let Some(actual) = payload(&snapshot) else {
        return Observation::Mismatch;
    };
    let expected = super::identity(kind, case, change);
    let generation = super::journal_claim::generation_suffix(actual, &expected);
    if actual != expected && generation.is_none() {
        #[cfg(test)]
        if change.is_none() {
            super::journal_claim::drop_observed_mismatch(kind, case);
        }
        return Observation::Mismatch;
    }
    Observation::Owned(head.clone(), generation)
}

#[cfg(test)]
pub(crate) fn bound_in(root: &std::path::Path, kind: &str, case: &str) -> Bound {
    if native_store::open_state(root, false).is_none() {
        return Bound::Unreadable;
    }
    match observe_directory(
        &super::operation_dir(root, kind, case, None),
        kind,
        case,
        None,
    ) {
        Observation::Owned(_, Some((name, digest))) => Bound::Generation(name, digest),
        Observation::Absent | Observation::Owned(_, None) => Bound::Plain,
        Observation::Mismatch => Bound::Mismatch,
        Observation::Empty | Observation::Unreadable => Bound::Unreadable,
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
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_JOURNAL_STAT").is_some() {
        return Err(std::io::Error::other("journal stat"));
    }
    let meta = std::fs::symlink_metadata(dir)?;
    #[cfg(test)]
    if meta.is_dir() && std::env::var_os("SIM_WORLD_NATIVE_FAIL_BOUND_STAT").is_some() {
        return Err(std::io::Error::other("bound stat"));
    }
    Ok(meta)
}

pub(crate) fn take_stage(kind: &str, case: &str) -> Option<Staged> {
    let staged = STAGED.take()?;
    if staged.kind == kind && staged.case == case {
        Some(staged)
    } else {
        STAGED.set(Some(staged));
        None
    }
}

fn payload(snapshot: &sim_lib_journal::VerifiedSnapshot) -> Option<&[u8]> {
    entry_payload(snapshot, snapshot.entries().last()?)
}

fn entry_payload<'a>(
    snapshot: &'a sim_lib_journal::VerifiedSnapshot,
    entry: &JournalEntry,
) -> Option<&'a [u8]> {
    if entry.kind.as_qualified_str() != "world/caller" || entry.payloads.len() != 1 {
        return None;
    }
    let datum = snapshot.datum(&entry.payloads[0])?;
    exact_bytes(datum)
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
