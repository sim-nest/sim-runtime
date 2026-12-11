// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Keeps owner write available while a journal directory is created.
//!
//! The directory port asks for mode 0777 on each new directory and 0666 on
//! each new file. The kernel then applies the process mask. A mask that
//! removes owner write leaves a directory the owner cannot add to, and the
//! next create fails. Group and other bits stay as the caller set them.

use std::cell::Cell;
use std::sync::{Mutex, MutexGuard};

use rustix::fs::Mode;
use rustix::process::umask;

static MASK: Mutex<()> = Mutex::new(());

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

pub(super) struct OwnerWrite {
    previous: Option<Mode>,
    lock: Option<MutexGuard<'static, ()>>,
}

impl OwnerWrite {
    pub(super) fn hold() -> Self {
        if DEPTH.with(Cell::get) > 0 {
            DEPTH.with(|depth| depth.set(depth.get().saturating_add(1)));
            return Self {
                previous: None,
                lock: None,
            };
        }
        let lock = MASK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        DEPTH.with(|depth| depth.set(1));
        let previous = relax_owner_write();
        Self {
            previous,
            lock: Some(lock),
        }
    }
}

impl Drop for OwnerWrite {
    fn drop(&mut self) {
        if self.lock.is_none() {
            DEPTH.with(|depth| depth.set(depth.get().saturating_sub(1)));
            return;
        }
        if let Some(previous) = self.previous.take() {
            let _ = umask(previous);
        }
        DEPTH.with(|depth| depth.set(0));
    }
}

fn relax_owner_write() -> Option<Mode> {
    let Some(mask) = process_mask() else {
        return Some(umask(Mode::from_raw_mode(0o022)));
    };
    // Keep a normal group and other mask. 0200 becomes 0022, so a new
    // directory is 0755 and a new file is 0644. 0077 stays 0077.
    let relaxed = (mask | 0o022) & !0o200;
    if relaxed == mask {
        return None;
    }
    Some(umask(Mode::from_raw_mode(relaxed)))
}

fn process_mask() -> Option<u32> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("Umask:") else {
            continue;
        };
        return u32::from_str_radix(rest.trim(), 8).ok();
    }
    None
}
