// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bond a stage function issues when its check holds.
//!
//! Qualification reads this value back. The mac covers the counter and
//! the body. A copied digest does not match. A fresh process matches a
//! bond the stage owner recorded under the native directory.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use sha2::{Digest, Sha256};

#[path = "stage_observation.rs"]
mod observation;

/// Bond a stage function issues when its check holds.
///
/// The mac covers the counter and the body. A copied digest does not match.
/// A fresh process matches a bond the stage owner recorded under the native
/// directory. A process with no record of the bond does not.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutionBond {
    mac: [u8; 32],
}

impl ExecutionBond {
    pub(super) fn issue(body: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let mac = mac_for(n, body);
        if observation::persist(n, body, &mac) {
            registry()
                .lock()
                .expect("stage bond registry")
                .insert(mac, body.to_owned());
        }
        Self { mac }
    }

    /// Hash of `body` without recording an execution.
    #[cfg(test)]
    pub(crate) fn digest_hex(body: &str) -> String {
        encode_mac(pure_mac(body))
    }

    pub(crate) fn invalid() -> Self {
        Self { mac: [0; 32] }
    }

    pub(crate) fn matches(&self, body: &str) -> bool {
        let saved = registry()
            .lock()
            .expect("stage bond registry")
            .get(&self.mac)
            .cloned();
        if saved.as_deref() == Some(body) {
            return true;
        }
        observation::matches_recorded(&self.mac, body)
    }

    pub(crate) fn encode(&self) -> String {
        encode_mac(self.mac)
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

fn registry() -> &'static Mutex<HashMap<[u8; 32], String>> {
    static REGISTRY: LazyLock<Mutex<HashMap<[u8; 32], String>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    &REGISTRY
}

static NEXT: AtomicU64 = AtomicU64::new(1);

fn mac_for(counter: u64, body: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"sim-lib-world.stage-execution-bond.v1");
    hasher.update([0]);
    hasher.update(counter.to_le_bytes());
    hasher.update(body.as_bytes());
    let digest = hasher.finalize();
    let mut mac = [0u8; 32];
    mac.copy_from_slice(&digest);
    mac
}

#[cfg(test)]
pub(super) fn set_observation_root(path: Option<std::path::PathBuf>) {
    observation::set_root(path);
}

pub(super) fn recorded_for(occurrence: &str) -> bool {
    observation::recorded_stage_one(occurrence)
}

pub(crate) fn recorded_pairs() -> Vec<(String, String)> {
    observation::recorded_pairs()
}

pub(crate) use observation::note_selected;
pub(crate) use observation::{CleanupCommit, cleanup_matches, record_cleanup};
pub(crate) use observation::{PublicationHold, publication_is_nested};

pub(crate) use observation::SuccessionRead;

pub(crate) fn read_succession() -> Option<String> {
    observation::read_succession()
}

pub(crate) fn read_succession_state() -> SuccessionRead {
    observation::read_succession_state()
}

pub(crate) fn observation_root() -> Option<std::path::PathBuf> {
    observation::observation_root()
}

pub(crate) fn begin_succession() -> bool {
    observation::begin_succession()
}

pub(crate) fn succession_is_open() -> bool {
    observation::is_open()
}

pub(crate) fn note_if_open(
    record: sim_kernel::Datum,
) -> Result<sim_kernel::Datum, crate::WorldError> {
    observation::note_if_open(record)
}

pub(crate) fn note_records_if_open(
    records: &[&sim_kernel::Datum],
) -> Result<Option<String>, crate::WorldError> {
    observation::note_records_if_open(records)
}

pub(crate) fn note_with_log(
    record: sim_kernel::Datum,
) -> Result<(sim_kernel::Datum, Option<String>), crate::WorldError> {
    observation::note_with_log(record)
}

pub(crate) fn publish_succession(record: &sim_kernel::Datum) -> Option<String> {
    observation::publish_succession(record)
}

fn encode_mac(mac: [u8; 32]) -> String {
    mac.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
fn pure_mac(body: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"sim-lib-world.stage-execution-bond.v1");
    hasher.update([0]);
    hasher.update(body.as_bytes());
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}
