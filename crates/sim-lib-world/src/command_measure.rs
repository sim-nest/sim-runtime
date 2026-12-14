// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loaded `measure` verbs.
//!
//! Each verb calls the measurement that owns that row. A name this module
//! does not know is a usage refusal. The replay row records a cold sample
//! and does not apply a ceiling. The hot row applies the fixed five-minute
//! bound and does not clear support 9. The hold row records the heartbeat
//! gaps while the native store lock stays held. The bare verb retains
//! `measure-hold`. An occurrence argument retains that occurrence. It uses
//! the fixed five-second bound and does not clear support 9. The proof row
//! times one shipped cold assay, records elapsed-ms, and does not apply a
//! ceiling or clear support 9.
//! The cold row times the shipped cold-stage command the same way.

use sim_kernel::{Datum, Result, Symbol};

#[path = "prove_measure.rs"]
mod prove_measure;

use super::Outcome;
use crate::plan;
use crate::query;
use crate::seal_compile;

impl super::WorldEntrypoint {
    /// Dispatches one loaded `measure` name.
    pub(super) fn measure_at(&self, name: &str) -> Result<Outcome> {
        match name {
            "status" => self.measure_status_outcome(),
            "why" => self.measure_outcome(),
            "plan" => self.measure_plan_outcome(),
            "seal" => self.measure_seal_outcome(),
            "stop" => self.measure_stop_outcome(),
            "cleanup" => self.measure_cleanup_outcome(),
            "hold" => self.measure_hold_for("measure-hold"),
            "missed" => self.measure_missed_outcome(),
            "replay" => self.measure_replay_outcome(),
            "hot" => self.measure_hot_outcome(),
            "proof" => self.measure_proof_outcome(),
            "cold" => self.measure_cold_outcome(),
            _ => Ok(Outcome::Refused {
                call: "usage".to_owned(),
                reason: "usage".to_owned(),
            }),
        }
    }

    fn measure_status_outcome(&self) -> Result<Outcome> {
        self.cached_outcome(query::measure_status(), "status")
    }

    fn measure_outcome(&self) -> Result<Outcome> {
        self.cached_outcome(query::measure_why(), "why")
    }

    fn cached_outcome(
        &self,
        measured: Result<query::MeasuredQuery, crate::WorldError>,
        command: &'static str,
    ) -> Result<Outcome> {
        let measured = measured.map_err(super::eval_error)?;
        if measured.within_ceiling {
            Ok(Outcome::Value(measured.record))
        } else {
            Ok(Outcome::OverCeiling {
                value: measured.record,
                command,
            })
        }
    }

    fn measure_stop_outcome(&self) -> Result<Outcome> {
        let measured = crate::stop_ack::measure_stop().map_err(super::eval_error)?;
        if measured.within_ceiling {
            Ok(Outcome::Value(measured.record))
        } else {
            Ok(Outcome::OverCeiling {
                value: measured.record,
                command: "stop",
            })
        }
    }

    fn measure_cleanup_outcome(&self) -> Result<Outcome> {
        crate::cleanup_beats::measure_cleanup()
            .map(Outcome::Value)
            .map_err(super::eval_error)
    }

    pub(super) fn measure_hold_for(&self, occurrence: &str) -> Result<Outcome> {
        let held =
            crate::completion::observe_native_cleanup(occurrence).map_err(super::eval_error)?;
        let work = query::HostWork::default();
        Ok(Outcome::Value(hold_record(
            &held,
            work.effects(),
            work.subprocesses(),
        )))
    }

    fn measure_missed_outcome(&self) -> Result<Outcome> {
        let measured = crate::missed_beat::measure_missed().map_err(super::eval_error)?;
        if measured.within_ceiling {
            Ok(Outcome::Value(measured.record))
        } else {
            Ok(Outcome::OverCeiling {
                value: measured.record,
                command: "missed",
            })
        }
    }

    fn measure_seal_outcome(&self) -> Result<Outcome> {
        seal_compile::run()
            .map(Outcome::Value)
            .map_err(super::eval_error)
    }

    fn measure_plan_outcome(&self) -> Result<Outcome> {
        let measured = plan::measure().map_err(super::eval_error)?;
        if measured.within_ceiling {
            Ok(Outcome::Value(measured.record))
        } else {
            Ok(Outcome::OverCeiling {
                value: measured.record,
                command: "plan",
            })
        }
    }

    fn measure_replay_outcome(&self) -> Result<Outcome> {
        crate::journal::measure_cold_replay()
            .map(|measured| Outcome::Value(measured.record))
            .map_err(super::eval_error)
    }

    fn measure_hot_outcome(&self) -> Result<Outcome> {
        let measured = crate::conduct::measure_hot().map_err(super::eval_error)?;
        if measured.within_ceiling {
            Ok(Outcome::Value(measured.record))
        } else {
            Ok(Outcome::OverCeiling {
                value: measured.record,
                command: "hot",
            })
        }
    }

    fn measure_proof_outcome(&self) -> Result<Outcome> {
        prove_measure::measure_cold_proof()
            .map(|measured| Outcome::Value(measured.record))
            .map_err(super::eval_error)
    }

    fn measure_cold_outcome(&self) -> Result<Outcome> {
        prove_measure::measure_cold_stage()
            .map(|measured| Outcome::Value(measured.record))
            .map_err(super::eval_error)
    }
}

fn hold_record(held: &crate::completion::NativeCleanup, effects: u64, subprocesses: u64) -> Datum {
    let intervals = held.intervals_ns();
    let max_ns = intervals.iter().copied().max().unwrap_or(0);
    let ceiling = crate::completion::NativeCleanup::silence_ceiling_ns();
    let within = !intervals.is_empty() && intervals.iter().all(|gap| *gap < ceiling);
    Datum::Node {
        tag: Symbol::qualified("world", "hold-measure-v1"),
        fields: vec![
            (Symbol::new("command"), Datum::String("hold".to_owned())),
            (
                Symbol::new("occurrence"),
                Datum::String(held.occurrence().to_owned()),
            ),
            (
                Symbol::new("samples"),
                query::count_datum(narrow(u128::try_from(intervals.len()).unwrap_or(u128::MAX))),
            ),
            (Symbol::new("max-ns"), query::count_datum(narrow(max_ns))),
            (
                Symbol::new("ceiling-ns"),
                query::count_datum(narrow(ceiling)),
            ),
            (Symbol::new("within"), Datum::Bool(within)),
            (
                Symbol::new("intervals-ns"),
                Datum::Vector(
                    intervals
                        .iter()
                        .copied()
                        .map(|gap| query::count_datum(narrow(gap)))
                        .collect(),
                ),
            ),
            (Symbol::new("effects"), query::count_datum(effects)),
            (
                Symbol::new("subprocesses"),
                query::count_datum(subprocesses),
            ),
            (Symbol::new("resident"), Datum::Bool(true)),
        ],
    }
}

fn narrow(value: u128) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}
