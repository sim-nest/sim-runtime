// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Distinguish a missing law journal from a journal that cannot be read.
//!
//! A snapshot error is not evidence that the law was never published.
//! Repair tracking refuses that call instead of treating it as a first
//! install.

use sim_lib_journal::JournalObject;

pub(crate) enum JournalState {
    Owned,
    Absent,
    Empty,
    Unreadable,
}

pub(crate) fn journal_state(kind: &str, case: &str) -> JournalState {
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
    // directory: a later repair records open before it publishes. A rival
    // head has entries that do not match and refuses below.
    if entries.is_empty() {
        return JournalState::Empty;
    }
    if entries.len() != 1 {
        return JournalState::Unreadable;
    }
    let entry = &entries[0];
    if entry.kind.as_qualified_str() != "world/caller" || entry.payloads.len() != 1 {
        return JournalState::Unreadable;
    }
    let expected = JournalObject::from_bytes(super::identity(kind, case, None));
    if snapshot.datum(&entry.payloads[0]) == Some(expected.datum()) {
        JournalState::Owned
    } else {
        JournalState::Unreadable
    }
}
