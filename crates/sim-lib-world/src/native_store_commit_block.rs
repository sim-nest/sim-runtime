// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One-shot faults for the second writer view.
//!
//! The first view returns before it reads the generation or the lock.
//! Each fault trips on the next check, which is that second view.

pub(super) fn generation_blocked() -> bool {
    #[cfg(test)]
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_SECOND_GENERATION").is_some()
            && SEEN.fetch_add(1, Ordering::Relaxed) == 0
    }
    #[cfg(not(test))]
    {
        false
    }
}

pub(super) fn open_view(
    dir: &std::fs::File,
    lock: &std::fs::File,
    kind: &str,
    case: &str,
    parent: &crate::converge::caller_journal::Observation,
) -> super::WriterView {
    if !super::super::repair::absent_seal_keeps_staged(dir, lock, kind, case, parent)
        && !backup_lists(dir, lock, kind, case)
    {
        return super::WriterView::Missing;
    }
    let name = format!("{kind}-{case}");
    match super::super::classify(dir, &name) {
        super::super::MarkerKind::Committed => {}
        super::super::MarkerKind::Unreadable => {
            return match super::super::dir::view_hold(dir, lock) {
                super::super::LockHold::Replaced => super::WriterView::Replaced,
                _ => super::WriterView::Unreadable,
            };
        }
        _ => return super::WriterView::Missing,
    }
    match super::super::dir::view_hold(dir, lock) {
        super::super::LockHold::Same => super::WriterView::Held,
        super::super::LockHold::Replaced => super::WriterView::Replaced,
        super::super::LockHold::Unreadable => super::WriterView::Unreadable,
    }
}

pub(super) fn kept(dir: &std::fs::File, lock: &std::fs::File, kind: &str, case: &str) -> bool {
    super::super::sync_directory(dir)
        && super::super::lock_bound(dir, lock)
        && (super::super::stage::primary_sealed(dir, lock) || backup_lists(dir, lock, kind, case))
}

fn backup_lists(dir: &std::fs::File, lock: &std::fs::File, kind: &str, case: &str) -> bool {
    if !matches!(
        super::super::stage::seal_of(dir, lock, super::super::stage::PRIMARY),
        super::super::stage::Seal::Absent
    ) {
        return false;
    }
    let (Ok(primary), Ok(backup)) = (
        super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.1),
        super::super::stage::receipt_hex(dir, super::super::stage::BAK.1),
    ) else {
        return false;
    };
    let super::super::stage::Seal::Match(bytes) =
        super::super::stage::seal_of(dir, lock, super::super::stage::BAK)
    else {
        return false;
    };
    let line = format!("{kind}-{case}");
    if !super::super::head::parse(&bytes)
        .is_some_and(|parsed| parsed.laws.iter().any(|law| law == &line))
    {
        return false;
    }
    if primary == backup {
        return true;
    }
    let (Ok(primary_seal), Ok(backup_seal)) = (
        super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.2),
        super::super::stage::receipt_hex(dir, super::super::stage::BAK.2),
    ) else {
        return false;
    };
    primary_seal == backup_seal
}

pub(super) fn lock_view_blocked() -> bool {
    #[cfg(test)]
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_SECOND_LOCK_HOLD").is_some()
            && SEEN.fetch_add(1, Ordering::Relaxed) == 0
    }
    #[cfg(not(test))]
    {
        false
    }
}

pub(super) fn detach_prior_guard(dir: &std::fs::File) -> bool {
    #[cfg(test)]
    {
        super::super::hooks::detach_prior_guard(dir)
    }
    #[cfg(not(test))]
    {
        let _ = dir;
        false
    }
}
