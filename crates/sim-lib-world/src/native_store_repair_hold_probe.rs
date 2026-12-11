// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Probe names for one hard-link attempt.
//!
//! Each name carries a urandom mark plus this process's counter. No
//! mark means no name, so the caller leaves the hold in place.

use std::io::Read;

pub(super) fn fresh_probe_name(name: &str) -> Option<String> {
    let mark = probe_mark()?;
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    Some(format!("{name}.link-probe-x{mark:x}-{n}"))
}

fn probe_mark() -> Option<u64> {
    // A wall-clock value can repeat, so it is not a mark.
    #[cfg(test)]
    if super::hooks::fail_probe_entropy() {
        return None;
    }
    let mut bits = [0u8; 8];
    let Ok(mut file) = std::fs::File::open("/dev/urandom") else {
        return None;
    };
    if file.read_exact(&mut bits).is_err() {
        return None;
    }
    let value = u64::from_ne_bytes(bits);
    if value == 0 { None } else { Some(value) }
}
