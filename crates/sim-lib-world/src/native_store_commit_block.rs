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
) -> super::WriterView {
    if !super::super::repair::absent_seal_keeps_staged(dir, lock, kind, case) {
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
