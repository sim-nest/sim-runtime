// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Monotonic cleanup trace for one native occurrence.
//!
//! The portable cleanup command still counts logical ticks. This trace
//! times the cleanup owner's held resource with `Instant`: start, each
//! heartbeat while that resource stays held, and the instant after
//! release. Support 9 reads the value `observe_for` returns. Quiet effect
//! counts do not, and a file created after release does not.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::WorldError;

const LIMIT: Duration = Duration::from_secs(5);
const LIMIT_NS: u128 = LIMIT.as_nanos();

/// Cleanup intervals measured while one owned resource stayed held.
///
/// The bond matches only in the process that measured the trace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeCleanup {
    occurrence: String,
    intervals_ns: Vec<u128>,
    bond: Bond,
}

impl NativeCleanup {
    /// Reports whether this trace is the selected occurrence and every
    /// captured interval is strictly under five seconds.
    #[must_use]
    pub fn bound_to(&self, occurrence: &str) -> bool {
        !occurrence.is_empty() && self.occurrence == occurrence && self.holds()
    }

    /// Reports whether every captured interval is strictly under five seconds.
    #[must_use]
    pub fn holds(&self) -> bool {
        !self.intervals_ns.is_empty()
            && self.intervals_ns.iter().all(|gap| *gap < LIMIT_NS)
            && self.bond.matches(&self.body())
    }

    /// Identity mixed into the seal digest.
    #[must_use]
    pub fn digest_token(&self) -> String {
        self.body()
    }

    fn issue(occurrence: &str, intervals_ns: Vec<u128>) -> Self {
        let cleanup = Self {
            occurrence: occurrence.to_owned(),
            intervals_ns,
            bond: Bond::invalid(),
        };
        let bond = Bond::issue(&cleanup.body());
        Self { bond, ..cleanup }
    }

    fn body(&self) -> String {
        let listed = self
            .intervals_ns
            .iter()
            .map(u128::to_string)
            .collect::<Vec<_>>()
            .join(",");
        format!("native-cleanup|{}|{listed}", self.occurrence)
    }
}

/// Measures one healthy trace for `occurrence` while its resource is held.
///
/// The samples start after the cleanup owner has admitted the resource,
/// include a heartbeat taken before release, and end after release.
///
/// # Errors
/// Returns an error when the resource is not held, release leaves it held,
/// or any interval reaches five seconds.
pub fn observe_for(occurrence: &str) -> Result<NativeCleanup, WorldError> {
    classify(
        occurrence,
        &crate::cleanup_beats::measure_held_intervals(Duration::ZERO)?,
    )
}

/// Holds the owned resource, stays silent for five seconds, and refuses that trace.
///
/// # Errors
/// Returns an error when that silence is accepted or the resource is not held.
#[cfg(test)]
pub(crate) fn silence_is_refused() -> Result<(), WorldError> {
    let intervals = crate::cleanup_beats::measure_held_intervals(LIMIT)?;
    match classify("silence-subject", &intervals) {
        Err(error) if error.to_string().contains("cleanup-silence") => Ok(()),
        Ok(_) => Err(fault("five-second silence was accepted")),
        Err(error) => Err(error),
    }
}

fn classify(occurrence: &str, intervals: &[u128]) -> Result<NativeCleanup, WorldError> {
    if intervals.len() < 3 || intervals.iter().any(|gap| *gap >= LIMIT_NS) {
        return Err(fault("cleanup-silence"));
    }
    Ok(NativeCleanup::issue(occurrence, intervals.to_vec()))
}

fn fault(text: &str) -> WorldError {
    WorldError::Qualification(text.to_owned())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Bond {
    mac: [u8; 32],
}

impl Bond {
    fn issue(body: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let mut hasher = Sha256::new();
        hasher.update(b"sim-lib-world.native-cleanup-bond.v1");
        hasher.update([0]);
        hasher.update(n.to_le_bytes());
        hasher.update(body.as_bytes());
        let digest = hasher.finalize();
        let mut mac = [0u8; 32];
        mac.copy_from_slice(&digest);
        registry()
            .lock()
            .expect("cleanup bond registry")
            .insert(mac, body.to_owned());
        Self { mac }
    }

    fn invalid() -> Self {
        Self { mac: [0; 32] }
    }

    fn matches(&self, body: &str) -> bool {
        registry()
            .lock()
            .expect("cleanup bond registry")
            .get(&self.mac)
            .is_some_and(|saved| saved == body)
    }
}

fn registry() -> &'static Mutex<HashMap<[u8; 32], String>> {
    static REGISTRY: LazyLock<Mutex<HashMap<[u8; 32], String>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    &REGISTRY
}

static NEXT: AtomicU64 = AtomicU64::new(1);
