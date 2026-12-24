// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wall time from a missed heartbeat's deadline until the observer exposes it.
//!
//! [`super::classify_session`] times the classification call. It does not
//! know when the heartbeat was due. This observer takes the deadline, waits
//! out a late wakeup inside that interval, classifies, and then reads the
//! wall clock. The missed-beat handler record stays on its own path.

#![cfg_attr(not(test), allow(dead_code))]

use std::thread;
use std::time::{Duration, Instant};

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

pub(crate) struct StallExposure {
    pub(crate) record: Datum,
    pub(crate) samples_us: Vec<u64>,
    pub(crate) p95_us: u64,
}

/// Fixed classification-dispatch bound: thirty seconds, in
/// nanoseconds. The nanosecond classification is the visible
/// one; the microsecond record above truncates below it.
pub(crate) const STALL_CEILING_NS: u64 = 30_000_000_000;

/// Reports whether a nearest-rank p95 in native nanoseconds
/// meets the stall bound. The boundary is inclusive: it admits
/// `STALL_CEILING_NS` and refuses `STALL_CEILING_NS + 1`.
#[must_use]
pub(crate) fn within_stall_ceiling_ns(p95_ns: u64) -> bool {
    p95_ns <= STALL_CEILING_NS
}

/// Nearest-rank p95 of native nanosecond samples, or `None`
/// when there are no samples. Sorts a copy; input order is
/// irrelevant.
pub(crate) fn stall_p95_ns(samples_ns: &[u64]) -> Option<u64> {
    if samples_ns.is_empty() {
        return None;
    }
    let mut ordered = samples_ns.to_vec();
    ordered.sort_unstable();
    Some(ordered[query::nearest_rank_p95(samples_ns.len())])
}

pub(crate) struct StallExposureNs {
    pub(crate) record: Datum,
    pub(crate) samples_ns: Vec<u64>,
    pub(crate) p95_ns: u64,
}

/// Measures `samples` stall exposures in native nanoseconds.
///
/// Same shape as [`measure_stall_exposure`], but the sample is
/// the raw `Duration` from the deadline through classification
/// in nanoseconds, so a one-nanosecond excess over the bound
/// is visible instead of truncated away.
///
/// # Errors
///
/// Returns an error when `samples` is zero or classification
/// does not leave a blocked worker stalled at the bound.
pub(crate) fn measure_stall_exposure_ns(
    samples: usize,
    wakeup_delay: Duration,
) -> Result<StallExposureNs, WorldError> {
    if samples == 0 {
        return Err(WorldError::Qualification(
            "stall exposure needs a sample".to_owned(),
        ));
    }
    let mut raw = Vec::with_capacity(samples);
    for index in 0..samples {
        let deadline = Instant::now();
        if !wakeup_delay.is_zero() {
            let wake = deadline + wakeup_delay;
            while Instant::now() < wake {
                thread::sleep(wake.saturating_duration_since(Instant::now()));
            }
        }
        let mut session = super::open_session(&super::unit_id(index))?;
        let (_row, _classification_us) = super::classify_session(&mut session, index, "blocked")?;
        raw.push(u64::try_from(deadline.elapsed().as_nanos()).unwrap_or(u64::MAX));
    }
    let p95_ns = stall_p95_ns(&raw).expect("non-empty samples");
    Ok(StallExposureNs {
        record: exposure_datum_ns(&raw, p95_ns),
        samples_ns: raw,
        p95_ns,
    })
}

fn exposure_datum_ns(raw: &[u64], p95_ns: u64) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "stall-exposure-ns-v1"),
        fields: vec![
            (
                Symbol::new("samples"),
                query::count_datum(super::count_usize(raw.len())),
            ),
            (Symbol::new("p95-ns"), query::count_datum(p95_ns)),
            (
                Symbol::new("raw-ns"),
                Datum::Vector(raw.iter().copied().map(query::count_datum).collect()),
            ),
        ],
    }
}

/// Measures `samples` exposures.
///
/// `wakeup_delay` is time the observer stays silent after the deadline and
/// before classification. Zero is the healthy control. The sample is raw
/// microseconds from the deadline through classification.
///
/// # Errors
///
/// Returns an error when `samples` is zero or classification does not leave
/// a blocked worker stalled at the bound.
pub(crate) fn measure_stall_exposure(
    samples: usize,
    wakeup_delay: Duration,
) -> Result<StallExposure, WorldError> {
    if samples == 0 {
        return Err(WorldError::Qualification(
            "stall exposure needs a sample".to_owned(),
        ));
    }
    let mut raw = Vec::with_capacity(samples);
    for index in 0..samples {
        let deadline = Instant::now();
        if !wakeup_delay.is_zero() {
            let wake = deadline + wakeup_delay;
            while Instant::now() < wake {
                thread::sleep(wake.saturating_duration_since(Instant::now()));
            }
        }
        let mut session = super::open_session(&super::unit_id(index))?;
        let (_row, _classification_us) = super::classify_session(&mut session, index, "blocked")?;
        raw.push(super::micros(deadline.elapsed()));
    }
    let mut ordered = raw.clone();
    ordered.sort_unstable();
    let p95_us = ordered[query::nearest_rank_p95(samples)];
    Ok(StallExposure {
        record: exposure_datum(&raw, p95_us),
        samples_us: raw,
        p95_us,
    })
}

fn exposure_datum(raw: &[u64], p95_us: u64) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "stall-exposure-v1"),
        fields: vec![
            (
                Symbol::new("samples"),
                query::count_datum(super::count_usize(raw.len())),
            ),
            (Symbol::new("p95-us"), query::count_datum(p95_us)),
            (
                Symbol::new("raw-us"),
                Datum::Vector(raw.iter().copied().map(query::count_datum).collect()),
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use sim_kernel::Datum;

    use super::super::CEILING_US;
    use super::super::within_missed_ceiling;
    use super::measure_stall_exposure;

    fn field<'a>(value: &'a Datum, name: &str) -> &'a Datum {
        let Datum::Node { tag, fields } = value else {
            panic!("stall exposure record, got {value:?}");
        };
        assert_eq!(tag.as_qualified_str(), "world/stall-exposure-v1");
        assert!(
            fields
                .iter()
                .all(|(symbol, _)| symbol.as_qualified_str() != "p95-ms")
        );
        fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == name)
            .map(|(_, found)| found)
            .unwrap_or_else(|| panic!("missing {name}"))
    }

    fn count(value: &Datum) -> u64 {
        let Datum::Number(number) = value else {
            panic!("count, got {value:?}");
        };
        number.canonical.parse().expect("count")
    }

    #[test]
    fn a_healthy_observer_stays_inside_thirty_seconds() {
        let measured = measure_stall_exposure(5, Duration::ZERO).expect("healthy exposure");
        assert_eq!(measured.samples_us.len(), 5);
        assert!(
            measured
                .samples_us
                .iter()
                .all(|sample| *sample <= CEILING_US)
        );
        assert!(within_missed_ceiling(measured.p95_us));
        assert_eq!(count(field(&measured.record, "p95-us")), measured.p95_us);
        assert_eq!(count(field(&measured.record, "samples")), 5);
    }

    #[test]
    fn a_thirty_one_second_wakeup_exceeds_the_bound() {
        let delay = Duration::from_secs(31);
        let measured = measure_stall_exposure(5, delay).expect("delayed exposure");
        assert!(
            measured
                .samples_us
                .iter()
                .all(|sample| *sample >= 31_000_000)
        );
        assert!(measured.p95_us > CEILING_US);
        assert!(!within_missed_ceiling(measured.p95_us));
        assert_eq!(count(field(&measured.record, "p95-us")), measured.p95_us);
        assert_ne!(measured.p95_us / 1_000, measured.p95_us);
    }

    #[test]
    fn a_healthy_observer_stays_inside_thirty_seconds_in_nanoseconds() {
        let measured = super::measure_stall_exposure_ns(5, Duration::ZERO).expect("healthy ns");
        assert_eq!(measured.samples_ns.len(), 5);
        assert!(
            measured
                .samples_ns
                .iter()
                .all(|sample| *sample <= super::STALL_CEILING_NS)
        );
        assert!(super::within_stall_ceiling_ns(measured.p95_ns));
        let Datum::Node { fields, .. } = &measured.record else {
            panic!("stall exposure ns record");
        };
        let p95 = fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == "p95-ns")
            .map(|(_, found)| count(found))
            .expect("p95-ns");
        assert_eq!(p95, measured.p95_ns);
    }

    #[test]
    fn a_thirty_one_second_wakeup_exceeds_the_bound_in_nanoseconds() {
        let measured =
            super::measure_stall_exposure_ns(5, Duration::from_secs(31)).expect("delayed ns");
        assert!(measured.p95_ns > super::STALL_CEILING_NS);
        assert!(!super::within_stall_ceiling_ns(measured.p95_ns));
    }

    #[test]
    fn one_case_at_limit_plus_one_nanosecond_flips_the_p95() {
        // Nearest-rank p95 of 100 samples is the 95th value
        // (index 94). With 95 cases at the limit and 5 one
        // nanosecond above, the p95 is the limit and passes.
        let mut at_limit: Vec<u64> = vec![super::STALL_CEILING_NS; 95];
        at_limit.extend([super::STALL_CEILING_NS + 1; 5]);
        assert_eq!(
            super::stall_p95_ns(&at_limit),
            Some(super::STALL_CEILING_NS)
        );
        assert!(super::within_stall_ceiling_ns(
            super::stall_p95_ns(&at_limit).expect("p95")
        ));
        // Six cases at limit + 1 push the 95th value over.
        let mut over: Vec<u64> = vec![super::STALL_CEILING_NS; 94];
        over.extend([super::STALL_CEILING_NS + 1; 6]);
        assert_eq!(
            super::stall_p95_ns(&over),
            Some(super::STALL_CEILING_NS + 1)
        );
        assert!(!super::within_stall_ceiling_ns(
            super::stall_p95_ns(&over).expect("p95")
        ));
        assert_eq!(super::stall_p95_ns(&[]), None);
        assert!(super::within_stall_ceiling_ns(super::STALL_CEILING_NS));
        assert!(!super::within_stall_ceiling_ns(super::STALL_CEILING_NS + 1));
    }
}
