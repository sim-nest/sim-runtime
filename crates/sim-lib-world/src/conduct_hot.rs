// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wall-clock hot no-op of the shipped quiet conductor.
//!
//! One untimed warmup opens a conductor and drives no-change. Each of the
//! twenty samples drives no-change again on that same conductor, including
//! the command datum. A fresh conductor is not a sample. The retained
//! conduct table is not a sample: a repeated `conduct quiet` returns one
//! record, and these samples do not read it. The bound is five minutes for
//! every sample. This record does not freeze a derived ceiling and does
//! not close support 9.

use std::time::Instant;

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

/// Samples after the untimed warmup.
pub(crate) const SAMPLES: usize = 20;

/// Fixed bound. Five minutes, in microseconds. The next microsecond is over.
pub(crate) const CEILING_US: u64 = 300_000_000;

const QUIET: &str = "quiescent invokes 0 journal same state planned";

/// One hot no-op measurement.
pub(crate) struct MeasuredHot {
    /// Rendered measurement the loaded command returns.
    pub(crate) record: Datum,
    /// Whether every sample is inside [`CEILING_US`].
    pub(crate) within_ceiling: bool,
}

/// Reports whether one sample meets the fixed five-minute bound.
#[must_use]
pub(crate) fn within_hot_ceiling(elapsed_us: u64) -> bool {
    elapsed_us <= CEILING_US
}

/// Times [`SAMPLES`] later no-change passes on the warmup conductor.
///
/// # Errors
/// Returns an error when a drive invokes an effect, the shipped quiet
/// command disagrees, or a sample is not the quiescent no-op.
pub(crate) fn measure_hot() -> Result<MeasuredHot, WorldError> {
    let drive = super::drive::WarmedQuiet::open().map_err(broke)?;
    let (warm, invokes) = one_pass(&drive)?;
    check_quiet(&warm, invokes)?;
    let shipped = super::run("quiet")?;
    if shipped != warm {
        return Err(fault("shipped quiet command disagreed with the conductor"));
    }
    let mut raw_us = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let started = Instant::now();
        let (record, sample_invokes) = one_pass(&drive)?;
        let elapsed = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        check_quiet(&record, sample_invokes)?;
        if record != warm {
            return Err(fault("hot no-op sample changed the quiet record"));
        }
        raw_us.push(elapsed);
    }
    let max_us = raw_us.iter().copied().max().unwrap_or(u64::MAX);
    let within = raw_us.iter().copied().all(within_hot_ceiling);
    let fields = node_fields(&warm, "world/conduct-v1")?;
    Ok(MeasuredHot {
        record: render(
            max_us,
            &raw_us,
            within,
            count(fields, "effects"),
            count(fields, "invokes"),
            count(fields, "subprocesses"),
        ),
        within_ceiling: within,
    })
}

fn one_pass(drive: &super::drive::WarmedQuiet) -> Result<(Datum, u64), WorldError> {
    let law = drive.no_change().map_err(broke)?;
    let record = super::success("quiet", &law);
    Ok((record, law.invokes))
}

fn check_quiet(record: &Datum, invokes: u64) -> Result<(), WorldError> {
    if invokes != 0 {
        return Err(fault("quiet conduct invoked an effect"));
    }
    let fields = node_fields(record, "world/conduct-v1")?;
    if !is_text(fields, "case", "quiet") || !is_text(fields, "detail", QUIET) {
        return Err(fault("quiet conduct was not a no-op"));
    }
    if count(fields, "invokes") != 0
        || count(fields, "effects") != 0
        || count(fields, "subprocesses") != 0
        || !flag(fields, "resident")
    {
        return Err(fault("quiet conduct reported work"));
    }
    Ok(())
}

fn render(
    max_us: u64,
    raw_us: &[u64],
    within: bool,
    effects: u64,
    invokes: u64,
    subprocesses: u64,
) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "hot-measure-v1"),
        fields: vec![
            (Symbol::new("case"), Datum::String("quiet".to_owned())),
            (Symbol::new("ceiling-us"), query::count_datum(CEILING_US)),
            (Symbol::new("command"), Datum::String("hot".to_owned())),
            (Symbol::new("detail"), Datum::String(QUIET.to_owned())),
            (Symbol::new("effects"), query::count_datum(effects)),
            (Symbol::new("invokes"), query::count_datum(invokes)),
            (Symbol::new("max-us"), query::count_datum(max_us)),
            (
                Symbol::new("raw-us"),
                Datum::Vector(raw_us.iter().copied().map(query::count_datum).collect()),
            ),
            (Symbol::new("resident"), Datum::Bool(true)),
            (
                Symbol::new("samples"),
                query::count_datum(u64::try_from(SAMPLES).unwrap_or(u64::MAX)),
            ),
            (
                Symbol::new("subprocesses"),
                query::count_datum(subprocesses),
            ),
            (Symbol::new("within"), Datum::Bool(within)),
        ],
    }
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Result<&'a [(Symbol, Datum)], WorldError> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Ok(fields),
        _ => Err(fault("quiet conduct record is not the shipped node")),
    }
}

fn is_text(fields: &[(Symbol, Datum)], name: &str, expected: &str) -> bool {
    matches!(field(fields, name), Some(Datum::String(value)) if value == expected)
}

fn count(fields: &[(Symbol, Datum)], name: &str) -> u64 {
    let Some(Datum::Number(value)) = field(fields, name) else {
        return u64::MAX;
    };
    value.canonical.parse().unwrap_or(u64::MAX)
}

fn flag(fields: &[(Symbol, Datum)], name: &str) -> bool {
    matches!(field(fields, name), Some(Datum::Bool(true)))
}

fn field<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Option<&'a Datum> {
    fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
}

fn fault(text: &str) -> WorldError {
    WorldError::Qualification(text.to_owned())
}

fn broke(error: sim_lib_roadmap_runner::ServiceError) -> WorldError {
    WorldError::Qualification(super::drive::service_token(&error))
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    use super::{CEILING_US, QUIET, SAMPLES, within_hot_ceiling};

    #[test]
    fn hot_ceiling_admits_five_minutes_and_refuses_the_next_microsecond() {
        assert!(within_hot_ceiling(CEILING_US));
        assert!(!within_hot_ceiling(CEILING_US + 1));
    }

    #[test]
    fn measure_hot_uses_the_shipped_command() {
        let command = crate::WorldCommandLib::new().expect("command");
        let measured = crate::command::dispatch_argv(
            &command,
            &["sim".to_owned(), "measure".to_owned(), "hot".to_owned()],
        )
        .unwrap_or_else(|error| panic!("hot dispatch: {error}"));
        let fields = node(&measured, "world/hot-measure-v1");
        assert_eq!(text(fields, "command"), "hot");
        assert_eq!(text(fields, "case"), "quiet");
        assert_eq!(text(fields, "detail"), QUIET);
        assert_eq!(count(fields, "samples"), u64::try_from(SAMPLES).unwrap());
        assert_eq!(count(fields, "ceiling-us"), CEILING_US);
        assert_eq!(count(fields, "effects"), 0);
        assert_eq!(count(fields, "invokes"), 0);
        assert_eq!(count(fields, "subprocesses"), 0);
        assert!(flag(fields, "resident"));
        assert!(flag(fields, "within"));
        let raw = vector(fields, "raw-us");
        assert_eq!(raw.len(), SAMPLES);
        let max = count(fields, "max-us");
        assert_eq!(max, raw.iter().copied().max().unwrap());
        assert!(raw.iter().all(|sample| within_hot_ceiling(*sample)));
        let quiet = crate::command::dispatch_argv(
            &command,
            &["sim".to_owned(), "conduct".to_owned(), "quiet".to_owned()],
        )
        .unwrap_or_else(|error| panic!("quiet dispatch: {error}"));
        let quiet_fields = node(&quiet, "world/conduct-v1");
        assert_eq!(text(quiet_fields, "detail"), QUIET);
        assert_eq!(count(quiet_fields, "invokes"), 0);
    }

    fn node<'a>(value: &'a Datum, tag: &str) -> &'a [(sim_kernel::Symbol, Datum)] {
        let Datum::Node { tag: found, fields } = value else {
            panic!("hot record is not a node: {value:?}");
        };
        assert_eq!(found.as_qualified_str(), tag);
        fields
    }

    fn text<'a>(fields: &'a [(sim_kernel::Symbol, Datum)], name: &str) -> &'a str {
        let Datum::String(value) = field(fields, name) else {
            panic!("{name} is not text");
        };
        value
    }

    fn count(fields: &[(sim_kernel::Symbol, Datum)], name: &str) -> u64 {
        let Datum::Number(value) = field(fields, name) else {
            panic!("{name} is not a number");
        };
        value.canonical.parse().expect(name)
    }

    fn flag(fields: &[(sim_kernel::Symbol, Datum)], name: &str) -> bool {
        let Datum::Bool(value) = field(fields, name) else {
            panic!("{name} is not a bool");
        };
        *value
    }

    fn vector(fields: &[(sim_kernel::Symbol, Datum)], name: &str) -> Vec<u64> {
        let Datum::Vector(values) = field(fields, name) else {
            panic!("{name} is not a vector");
        };
        values
            .iter()
            .map(|value| {
                let Datum::Number(number) = value else {
                    panic!("{name} holds a non-number");
                };
                number.canonical.parse().expect(name)
            })
            .collect()
    }

    fn field<'a>(fields: &'a [(sim_kernel::Symbol, Datum)], name: &str) -> &'a Datum {
        fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == name)
            .map(|(_, value)| value)
            .unwrap_or_else(|| panic!("missing {name}"))
    }
}
