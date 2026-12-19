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
}
