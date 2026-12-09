// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Probe names for one hard-link attempt.
//!
//! Each name carries a fresh mark plus this process's counter. A later
//! process that reuses the pid does not retarget a leftover name.

use std::io::Read;

pub(super) fn fresh_probe_name(name: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    format!("{name}.link-probe-x{:x}-{n}", probe_mark())
}

fn probe_mark() -> u64 {
    let mut bits = [0u8; 8];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom")
        && file.read_exact(&mut bits).is_ok()
    {
        let value = u64::from_ne_bytes(bits);
        if value != 0 {
            return value;
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|stamp| stamp.as_nanos() as u64)
        .unwrap_or(1);
    nanos | 1
}
