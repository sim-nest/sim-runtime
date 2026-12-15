// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Monotonic cleanup trace for one native occurrence.
//!
//! Support 9 reads the intervals `observe_for` measured while the exclusive
//! flock on the native store lock stayed held. The samples are the instant
//! the flock was taken, a heartbeat before release, and the instant after
//! release. The directory is the native store directory. The same directory
//! keeps those intervals under the measured occurrence. A later process
//! checks the trace against the measuring owner's stored commitment, then
//! corroborates it with a new hold without replacing the original. Quiet
//! effect counts leave the gap open. A missing
//! native directory leaves it open. Five seconds of silence while the flock
//! stays held leaves it open. An absent, short, or mismatched record leaves
//! it open. A changed interval leaves it open, whether the file keeps the
//! old mac or carries a new mac for the replacement intervals.

use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::WorldError;

mod cleanup_retain;

const LIMIT: Duration = Duration::from_secs(5);
const LIMIT_NS: u128 = LIMIT.as_nanos();

/// Cleanup intervals measured while one owned resource stayed held.
///
/// The measuring process issues the bond for the trace it just took and
/// writes that bond with the intervals. A later process restores the same
/// bond when the recorded mac matches this occurrence and these intervals.
/// It does not issue a fresh bond from the file text. The mac is a public
/// hash, not a key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeCleanup {
    occurrence: String,
    intervals_ns: Vec<u128>,
    bond: Bond,
    /// The process either measured these intervals or independently checked
    /// the producer's commitment and corroborated it with a healthy live hold.
    live_hold: bool,
}

impl NativeCleanup {
    /// Reports whether this trace is the selected occurrence and every
    /// captured interval is strictly under five seconds.
    #[must_use]
    pub fn bound_to(&self, occurrence: &str) -> bool {
        !occurrence.is_empty() && self.occurrence == occurrence && self.holds()
    }

    /// Heartbeat gaps, in nanoseconds, taken while the flock stayed held.
    #[must_use]
    pub(crate) fn intervals_ns(&self) -> &[u128] {
        &self.intervals_ns
    }

    /// Occurrence whose native store lock was held.
    #[must_use]
    pub(crate) fn occurrence(&self) -> &str {
        &self.occurrence
    }

    /// Fixed silence bound. Five seconds is the contract gap, not a sample.
    #[must_use]
    pub(crate) fn silence_ceiling_ns() -> u128 {
        LIMIT_NS
    }

    /// Reports whether the original trace and a live hold meet the bound.
    ///
    /// The bond mac has to match these intervals. A substituted interval
    /// does not hold. Reopening the file checks that mac and still does
    /// not count as the measurement.
    #[must_use]
    pub fn holds(&self) -> bool {
        self.live_hold
            && healthy_intervals(&self.intervals_ns)
            && self.bond.covers(&self.body(), &self.intervals_ns)
    }

    /// Identity mixed into the seal digest.
    ///
    /// The seal records that the measured hold stayed under five seconds.
    /// The raw samples stay out of that digest, so a later healthy
    /// measurement does not rename the seal. The bond mac still covers
    /// the samples.
    #[must_use]
    pub fn digest_token(&self) -> String {
        self.body()
    }

    fn issue(occurrence: &str, intervals_ns: Vec<u128>) -> Self {
        let cleanup = Self {
            occurrence: occurrence.to_owned(),
            intervals_ns,
            bond: Bond::invalid(),
            live_hold: true,
        };
        let bond = Bond::issue(&cleanup.body(), &cleanup.intervals_ns);
        Self { bond, ..cleanup }
    }

    fn restore(occurrence: &str, recorded: cleanup_retain::RecordedHold) -> Option<Self> {
        let cleanup = Self {
            occurrence: occurrence.to_owned(),
            intervals_ns: recorded.intervals,
            bond: Bond::invalid(),
            live_hold: false,
        };
        if !healthy_intervals(&cleanup.intervals_ns) {
            return None;
        }
        let bond = Bond::restore(
            recorded.bond_n,
            recorded.bond_mac,
            &cleanup.body(),
            &cleanup.intervals_ns,
        )?;
        Some(Self { bond, ..cleanup })
    }

    fn body(&self) -> String {
        format!("native-cleanup|{}|under-5s", self.occurrence)
    }
}

/// Measures one healthy trace for `occurrence` while the native store flock is held.
///
/// The samples start when the exclusive flock is acquired, include the sync
/// performed on that hold, and end after release.
///
/// # Errors
/// Returns an error when the native store has no directory, the flock is not
/// held, or any interval reaches five seconds.
pub fn observe_for(occurrence: &str) -> Result<NativeCleanup, WorldError> {
    observe_hold(occurrence, Duration::ZERO)
}

/// Measures `occurrence` while its exclusive flock stays held for `pause`.
///
/// The clock includes the sync on that hold. A later acquisition is a
/// different operation and does not replace this trace.
///
/// # Errors
/// Returns an error when the native store has no directory, the flock is not
/// held, or any interval reaches five seconds.
pub(super) fn observe_hold(occurrence: &str, pause: Duration) -> Result<NativeCleanup, WorldError> {
    let root = native_root()?;
    let cleanup = classify(
        occurrence,
        &crate::converge::native_store::measure_lock_hold(&root, pause)?,
    )?;
    cleanup_retain::retain(
        &root,
        &cleanup.occurrence,
        &cleanup.intervals_ns,
        cleanup.bond.n,
        &cleanup.bond.mac,
    )?;
    remember_measured(&cleanup);
    Ok(cleanup)
}

type MeasuredKey = (u64, u64, String);

static LIVE_MEASURED: LazyLock<Mutex<HashMap<MeasuredKey, NativeCleanup>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn measured_key(occurrence: &str) -> Option<MeasuredKey> {
    let root = native_root().ok()?;
    let meta = std::fs::metadata(&root).ok()?;
    if !meta.is_dir() {
        return None;
    }
    Some((meta.dev(), meta.ino(), occurrence.to_owned()))
}

fn remember_measured(cleanup: &NativeCleanup) {
    if !cleanup.holds() {
        return;
    }
    let Some(key) = measured_key(&cleanup.occurrence) else {
        return;
    };
    let Ok(mut slot) = LIVE_MEASURED.lock() else {
        return;
    };
    slot.insert(key, cleanup.clone());
}

fn forget_measured(occurrence: &str) {
    let Some(key) = measured_key(occurrence) else {
        return;
    };
    let Ok(mut slot) = LIVE_MEASURED.lock() else {
        return;
    };
    slot.remove(&key);
}

fn live_measured(occurrence: &str) -> Option<NativeCleanup> {
    let key = measured_key(occurrence)?;
    let slot = LIVE_MEASURED.lock().ok()?;
    let found = slot.get(&key)?.clone();
    found.holds().then_some(found)
}

/// Verify the original trace and, in a later process, corroborate it with a
/// live hold. A completion read never publishes replacement intervals.
#[must_use]
pub(crate) fn cleanup_for(occurrence: &str) -> Option<NativeCleanup> {
    if let Some(live) = live_measured(occurrence) {
        if reopen_recorded(occurrence).is_some_and(|reopened| same_measurement(&live, &reopened)) {
            return Some(live);
        }
        forget_measured(occurrence);
        return None;
    }
    let original = reopen_recorded(occurrence)?;
    let root = native_root().ok()?;
    let live = crate::converge::native_store::measure_lock_hold(&root, Duration::ZERO).ok()?;
    if !healthy_intervals(&live) || !same_measurement(&original, &reopen_recorded(occurrence)?) {
        return None;
    }
    Some(NativeCleanup {
        live_hold: true,
        ..original
    })
}

fn same_measurement(live: &NativeCleanup, reopened: &NativeCleanup) -> bool {
    live.intervals_ns == reopened.intervals_ns
        && live.bond.n == reopened.bond.n
        && live.bond.mac == reopened.bond.mac
        && reopened
            .bond
            .covers(&reopened.body(), &reopened.intervals_ns)
}

/// Reopens the retained flock for `occurrence`.
///
/// A missing file, a short trace, a gap at five seconds, a different
/// occurrence, or a bond that does not match this occurrence returns
/// nothing. This does not take a new flock and does not issue a bond.
/// The reopened value does not report that this process measured the hold.
#[must_use]
pub(crate) fn reopen_recorded(occurrence: &str) -> Option<NativeCleanup> {
    let root = native_root().ok()?;
    let recorded = cleanup_retain::read_verified(&root, occurrence)?;
    NativeCleanup::restore(occurrence, recorded)
}

/// Restores the stored trace and marks the healthy hold this process just took.
pub(super) fn credit_retained(occurrence: &str) -> Option<NativeCleanup> {
    reopen_recorded(occurrence).map(|original| NativeCleanup {
        live_hold: true,
        ..original
    })
}

pub(super) fn hold_was_kept(error: &WorldError) -> bool {
    matches!(error, WorldError::Qualification(text) if text == "cleanup-kept")
}

fn native_root() -> Result<std::path::PathBuf, WorldError> {
    #[cfg(test)]
    {
        let chosen = CLEANUP_DIR.with(|slot| match &*slot.borrow() {
            CleanupChoice::Inherit => None,
            CleanupChoice::Absent => Some(Err(())),
            CleanupChoice::Dir(path) => Some(Ok(path.clone())),
        });
        if let Some(chosen) = chosen {
            return chosen.map_err(|()| fault("native flock was not held"));
        }
    }
    crate::converge::native_store::directory().ok_or_else(|| fault("native flock was not held"))
}

#[cfg(test)]
enum CleanupChoice {
    Inherit,
    Absent,
    Dir(std::path::PathBuf),
}

#[cfg(test)]
thread_local! {
    static CLEANUP_DIR: std::cell::RefCell<CleanupChoice> =
        const { std::cell::RefCell::new(CleanupChoice::Inherit) };
}

#[cfg(test)]
struct RestoreCleanup {
    previous: CleanupChoice,
    created: Option<std::path::PathBuf>,
}

#[cfg(test)]
impl Drop for RestoreCleanup {
    fn drop(&mut self) {
        let previous = std::mem::replace(&mut self.previous, CleanupChoice::Inherit);
        CLEANUP_DIR.with(|slot| *slot.borrow_mut() = previous);
        if let Some(dir) = self.created.take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

#[cfg(test)]
fn current_choice() -> CleanupChoice {
    CLEANUP_DIR.with(|slot| match &*slot.borrow() {
        CleanupChoice::Inherit => CleanupChoice::Inherit,
        CleanupChoice::Absent => CleanupChoice::Absent,
        CleanupChoice::Dir(path) => CleanupChoice::Dir(path.clone()),
    })
}

/// Runs `body` against a private native directory on this thread.
#[cfg(test)]
pub(super) fn with_native_dir<T>(body: impl FnOnce() -> T) -> T {
    let dir = crate::converge::native_store::private_hold_dir();
    let previous = current_choice();
    CLEANUP_DIR.with(|slot| *slot.borrow_mut() = CleanupChoice::Dir(dir.clone()));
    let _restore = RestoreCleanup {
        previous,
        created: Some(dir),
    };
    body()
}

/// Runs `body` with the native directory hidden on this thread.
#[cfg(test)]
pub(super) fn without_native_dir<T>(body: impl FnOnce() -> T) -> T {
    let previous = current_choice();
    CLEANUP_DIR.with(|slot| *slot.borrow_mut() = CleanupChoice::Absent);
    let _restore = RestoreCleanup {
        previous,
        created: None,
    };
    body()
}

/// Holds the native store flock, stays silent for five seconds, and refuses that trace.
///
/// # Errors
/// Returns an error when that silence is accepted or the flock is not held.
#[cfg(test)]
pub(crate) fn silence_is_refused() -> Result<(), WorldError> {
    let dir = crate::converge::native_store::private_hold_dir();
    let intervals = crate::converge::native_store::measure_lock_hold(&dir, LIMIT)?;
    let _ = std::fs::remove_dir_all(&dir);
    match classify("silence-subject", &intervals) {
        Err(error) if error.to_string().contains("cleanup-silence") => Ok(()),
        Ok(_) => Err(fault("five-second silence was accepted")),
        Err(error) => Err(error),
    }
}

fn classify(occurrence: &str, intervals: &[u128]) -> Result<NativeCleanup, WorldError> {
    if !healthy_intervals(intervals) {
        return Err(fault("cleanup-silence"));
    }
    Ok(NativeCleanup::issue(occurrence, intervals.to_vec()))
}

fn healthy_intervals(intervals: &[u128]) -> bool {
    intervals.len() >= 3 && intervals.iter().all(|gap| *gap < LIMIT_NS)
}

fn fault(text: &str) -> WorldError {
    WorldError::Qualification(text.to_owned())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Bond {
    n: u64,
    mac: [u8; 32],
}

impl Bond {
    fn issue(body: &str, intervals: &[u128]) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let mac = Self::mac_for(n, body, intervals);
        registry()
            .lock()
            .expect("cleanup bond registry")
            .insert(mac, body.to_owned());
        Self { n, mac }
    }

    fn restore(n: u64, mac: [u8; 32], body: &str, intervals: &[u128]) -> Option<Self> {
        if n == 0 || mac == [0; 32] || mac != Self::mac_for(n, body, intervals) {
            return None;
        }
        registry()
            .lock()
            .expect("cleanup bond registry")
            .insert(mac, body.to_owned());
        Some(Self { n, mac })
    }

    /// Public hash of the occurrence body and the interval values.
    ///
    /// Anyone can recompute it. A file that keeps this mac and changes an
    /// interval does not restore.
    fn mac_for(n: u64, body: &str, intervals: &[u128]) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(b"sim-lib-world.native-cleanup-bond.v1");
        hasher.update([0]);
        hasher.update(n.to_le_bytes());
        hasher.update(body.as_bytes());
        hasher.update([0]);
        let count = u64::try_from(intervals.len()).unwrap_or(u64::MAX);
        hasher.update(count.to_le_bytes());
        for gap in intervals {
            hasher.update(gap.to_le_bytes());
        }
        let digest = hasher.finalize();
        let mut mac = [0u8; 32];
        mac.copy_from_slice(&digest);
        mac
    }

    fn invalid() -> Self {
        Self { n: 0, mac: [0; 32] }
    }

    fn covers(&self, body: &str, intervals: &[u128]) -> bool {
        self.mac == Self::mac_for(self.n, body, intervals)
            && registry()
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

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    use super::observe_for;

    #[test]
    fn cleanup_measures_the_native_store_directory() {
        let home = std::path::Path::new("/home/operator");
        let fallback =
            crate::converge::native_store::directory_from(None, Some(home.as_os_str()), false);
        let mut expected = std::path::PathBuf::from(home);
        expected.extend([".local", "state", "sim", "world-native"]);
        assert_eq!(fallback.as_deref(), Some(expected.as_path()));
        assert!(
            crate::converge::native_store::directory_from(None, Some(home.as_os_str()), true)
                .is_none()
        );
        let explicit = std::path::Path::new("/srv/sim/world-native");
        assert_eq!(
            crate::converge::native_store::directory_from(
                Some(explicit.as_os_str()),
                Some(home.as_os_str()),
                false,
            )
            .as_deref(),
            Some(explicit)
        );
        let missing = observe_for("world-final").expect_err("memory store measured a flock");
        assert!(
            missing.to_string().contains("native flock was not held"),
            "{missing}"
        );
    }

    #[test]
    fn native_flock_missing_directory_leaves_support_9_open() {
        let missing = super::without_native_dir(|| observe_for("world-final"));
        let modeled = crate::cleanup_beats::measure_held_intervals(std::time::Duration::ZERO);
        let error = missing.expect_err("missing directory cleared support 9");
        assert!(
            error.to_string().contains("native flock was not held"),
            "{error}"
        );
        assert!(modeled.is_ok(), "modeled session ask failed: {modeled:?}");
    }

    #[test]
    fn measure_hold_uses_the_shipped_command() {
        let command = crate::WorldCommandLib::new().expect("command");
        let argv = ["sim".to_owned(), "measure".to_owned(), "hold".to_owned()];
        let missing = super::without_native_dir(|| crate::command::dispatch_argv(&command, &argv));
        let error = missing.expect_err("a hidden native directory returned a hold");
        assert!(error.contains("native flock was not held"), "{error}");
        let measured = super::with_native_dir(|| {
            crate::command::dispatch_argv(&command, &argv).expect("hold dispatch")
        });
        let Datum::Node { tag, fields } = &measured else {
            panic!("hold record is not a node: {measured:?}");
        };
        assert_eq!(tag.as_qualified_str(), "world/hold-measure-v1");
        assert_eq!(text(fields, "command"), "hold");
        assert_eq!(text(fields, "occurrence"), "measure-hold");
        let intervals = numbers(fields, "intervals-ns");
        assert!(intervals.len() >= 3, "flock hold recorded too few gaps");
        let ceiling = count(fields, "ceiling-ns");
        assert_eq!(ceiling, 5_000_000_000);
        assert!(intervals.iter().all(|gap| *gap < ceiling));
        let max_ns = intervals.iter().copied().max().unwrap_or(0);
        assert_eq!(count(fields, "max-ns"), max_ns);
        assert_eq!(
            count(fields, "samples"),
            u64::try_from(intervals.len()).unwrap()
        );
        assert!(flag(fields, "within"));
        assert_eq!(count(fields, "effects"), 0);
        assert_eq!(count(fields, "subprocesses"), 0);
        assert!(flag(fields, "resident"));
        eprintln!("hold-max-ns {max_ns}");
        let named_argv = [
            "sim".to_owned(),
            "measure".to_owned(),
            "hold".to_owned(),
            "selected-occurrence".to_owned(),
        ];
        let named = super::with_native_dir(|| {
            crate::command::dispatch_argv(&command, &named_argv).expect("named hold")
        });
        let Datum::Node { tag, fields } = &named else {
            panic!("named hold record is not a node: {named:?}");
        };
        assert_eq!(tag.as_qualified_str(), "world/hold-measure-v1");
        assert_eq!(text(fields, "occurrence"), "selected-occurrence");
    }

    #[test]
    fn the_measuring_process_keeps_the_hold() {
        let occurrence = format!("same-process-{}", std::process::id());
        let command = crate::WorldCommandLib::new().expect("command");
        let argv = [
            "sim".to_owned(),
            "measure".to_owned(),
            "hold".to_owned(),
            occurrence.clone(),
        ];
        super::with_native_dir(|| {
            crate::command::dispatch_argv(&command, &argv).expect("hold");
            let live = super::cleanup_for(&occurrence).expect("measured hold");
            assert!(live.holds(), "the measuring process dropped the hold");
            let reopened = super::reopen_recorded(&occurrence).expect("retained file");
            assert!(!reopened.holds(), "a reopened file measured the hold");
        });
    }

    #[test]
    fn a_rewritten_valid_bond_does_not_reuse_the_live_hold() {
        let occurrence = format!("rewrite-bond-{}", std::process::id());
        super::with_native_dir(|| {
            let live = super::observe_for(&occurrence).expect("hold");
            assert!(
                super::cleanup_for(&occurrence).is_some_and(|trace| trace.holds()),
                "the measuring process dropped the hold"
            );
            let root = super::native_root().expect("native dir");
            let path = root.join("cleanup-hold").join(&occurrence);
            let text = std::fs::read_to_string(&path).expect("hold file");
            let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
            let count: usize = lines[2].parse().expect("count");
            let original: u128 = lines[3].parse().expect("gap");
            let replacement = if original == 1 { 2 } else { 1 };
            assert_ne!(replacement, original);
            assert!(replacement < super::NativeCleanup::silence_ceiling_ns());
            lines[3] = replacement.to_string();
            let intervals: Vec<u128> = lines[3..3 + count]
                .iter()
                .map(|line| line.parse().expect("interval"))
                .collect();
            let bond_line = lines[3 + count].clone();
            let mut parts = bond_line.split(' ');
            assert_eq!(parts.next(), Some("bond"));
            let n: u64 = parts.next().expect("bond n").parse().expect("bond n");
            let mac = super::Bond::mac_for(n, &live.body(), &intervals);
            let mac_hex: String = mac.iter().map(|byte| format!("{byte:02x}")).collect();
            lines[3 + count] = format!("bond {n} {mac_hex}");
            let mut rewritten = lines.join("\n");
            rewritten.push('\n');
            use std::io::Write;
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&path)
                .expect("rewrite");
            file.write_all(rewritten.as_bytes()).expect("write");
            file.sync_all().expect("sync");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("mode");
            assert!(
                super::cleanup_for(&occurrence).is_none(),
                "a rewritten bond reused the live hold"
            );
        });
    }

    #[test]
    fn a_hold_stays_with_the_store_that_measured_it() {
        let occurrence = format!("store-switch-{}", std::process::id());
        super::with_native_dir(|| {
            super::observe_for(&occurrence).expect("hold");
            assert!(
                super::cleanup_for(&occurrence).is_some_and(|trace| trace.holds()),
                "the measuring store dropped the hold"
            );
            super::with_native_dir(|| {
                assert!(
                    super::cleanup_for(&occurrence).is_none(),
                    "another store returned this occurrence's hold"
                );
            });
            assert!(
                super::cleanup_for(&occurrence).is_some_and(|trace| trace.holds()),
                "returning to the measuring store lost the hold"
            );
        });
    }

    fn text<'a>(fields: &'a [(sim_kernel::Symbol, sim_kernel::Datum)], name: &str) -> &'a str {
        let sim_kernel::Datum::String(value) = field(fields, name) else {
            panic!("{name} is not text");
        };
        value
    }

    fn count(fields: &[(sim_kernel::Symbol, sim_kernel::Datum)], name: &str) -> u64 {
        let sim_kernel::Datum::Number(value) = field(fields, name) else {
            panic!("{name} is not a number");
        };
        value.canonical.parse().expect(name)
    }

    fn flag(fields: &[(sim_kernel::Symbol, sim_kernel::Datum)], name: &str) -> bool {
        let sim_kernel::Datum::Bool(value) = field(fields, name) else {
            panic!("{name} is not a bool");
        };
        *value
    }

    fn numbers(fields: &[(sim_kernel::Symbol, sim_kernel::Datum)], name: &str) -> Vec<u64> {
        let sim_kernel::Datum::Vector(values) = field(fields, name) else {
            panic!("{name} is not a vector");
        };
        values
            .iter()
            .map(|value| {
                let sim_kernel::Datum::Number(number) = value else {
                    panic!("{name} item is not a number");
                };
                number.canonical.parse().expect(name)
            })
            .collect()
    }

    fn field<'a>(
        fields: &'a [(sim_kernel::Symbol, sim_kernel::Datum)],
        name: &str,
    ) -> &'a sim_kernel::Datum {
        fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == name)
            .map(|(_, value)| value)
            .unwrap_or_else(|| panic!("missing {name}"))
    }

    #[test]
    fn native_flock_short_hold_binds_the_selected_occurrence() {
        let cleanup =
            super::with_native_dir(|| observe_for("world-final").expect("short flock hold"));
        assert!(cleanup.holds());
        assert!(cleanup.bound_to("world-final"));
        assert!(!cleanup.bound_to("other-occurrence"));
    }
}
