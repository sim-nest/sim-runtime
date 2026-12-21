// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Test seams for one lost ref-update reply.
//!
//! A blocked spawn never starts the process. A lost wait or abnormal
//! exit is observed only after that process has been waited on. A
//! signaled child is killed after spawn, so wait itself returns that
//! signal. A following destination read does not decide the receipt.

use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lost {
    Spawn,
    Wait,
    Abnormal,
    Signal,
}

std::thread_local! {
    static LOST: Cell<Option<Lost>> = const { Cell::new(None) };
    static HIDE_READ: Cell<bool> = const { Cell::new(false) };
    static AFTER_LOST: Cell<Option<fn()>> = const { Cell::new(None) };
    static SPAWNS: Cell<u8> = const { Cell::new(0) };
    static READ: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn reset() {
    SPAWNS.with(|slot| slot.set(0));
    READ.with(|slot| slot.set(false));
}

pub(super) fn take_block() -> bool {
    if LOST.with(|slot| slot.get()) == Some(Lost::Spawn) {
        LOST.with(|slot| slot.set(None));
        true
    } else {
        false
    }
}

pub(super) fn take_lost_status() -> bool {
    matches!(
        LOST.with(|slot| slot.replace(None)),
        Some(Lost::Wait | Lost::Abnormal)
    )
}

pub(super) fn take_signal() -> bool {
    if LOST.with(|slot| slot.get()) == Some(Lost::Signal) {
        LOST.with(|slot| slot.set(None));
        true
    } else {
        false
    }
}

pub(super) fn note_spawn() {
    SPAWNS.with(|slot| slot.set(slot.get().saturating_add(1)));
}

pub(super) fn prepare_read() -> bool {
    READ.with(|slot| slot.set(true));
    if let Some(hook) = AFTER_LOST.with(|slot| slot.take()) {
        hook();
    }
    HIDE_READ.with(|slot| slot.replace(false))
}

pub(in super::super) fn arm_block_spawn() {
    LOST.with(|slot| slot.set(Some(Lost::Spawn)));
}

pub(in super::super) fn arm_lose_wait() {
    LOST.with(|slot| slot.set(Some(Lost::Wait)));
}

pub(in super::super) fn arm_lose_exit() {
    LOST.with(|slot| slot.set(Some(Lost::Abnormal)));
}

pub(in super::super) fn arm_signal_child() {
    LOST.with(|slot| slot.set(Some(Lost::Signal)));
}

pub(in super::super) fn arm_hide_destination() {
    HIDE_READ.with(|slot| slot.set(true));
}

pub(in super::super) fn arm_after_lost(hook: fn()) {
    AFTER_LOST.with(|slot| slot.set(Some(hook)));
}

pub(in super::super) fn clear_lost_reply() {
    LOST.with(|slot| slot.set(None));
    HIDE_READ.with(|slot| slot.set(false));
    AFTER_LOST.with(|slot| slot.set(None));
    reset();
}

pub(in super::super) fn update_spawns() -> u8 {
    SPAWNS.with(|slot| slot.get())
}

pub(in super::super) fn destination_was_read() -> bool {
    READ.with(|slot| slot.get())
}
