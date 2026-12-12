// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bond a stage function issues when its check holds.
//!
//! Qualification reads this value back. A caller-built stage does not match it.

use sha2::{Digest, Sha256};

/// Bond a stage function issues when its check holds.
///
/// Qualification reads this value back. A caller-built stage does not match it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionBond {
    mac: [u8; 32],
}

impl ExecutionBond {
    pub(crate) fn issue(body: &str) -> Self {
        Self { mac: mac(body) }
    }

    pub(crate) fn invalid() -> Self {
        Self { mac: [0; 32] }
    }

    pub(crate) fn matches(&self, body: &str) -> bool {
        self.mac == mac(body)
    }

    pub(crate) fn encode(&self) -> String {
        self.mac.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    pub(crate) fn decode(hex: &str) -> Option<Self> {
        if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        let mut mac = [0u8; 32];
        for (index, slot) in mac.iter_mut().enumerate() {
            *slot = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
        }
        Some(Self { mac })
    }
}

fn mac(body: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"sim-lib-world.stage-execution-bond.v1");
    hasher.update([0]);
    hasher.update(body.as_bytes());
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}
