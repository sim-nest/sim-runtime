// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loaded `measure` verbs.
//!
//! Each verb calls the measurement that owns that row. A name this module
//! does not know is a usage refusal. The replay row records a cold sample
//! and does not apply a ceiling. The hot row applies the fixed five-minute
//! bound and does not clear support 9.

use sim_kernel::Result;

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
            "missed" => self.measure_missed_outcome(),
            "replay" => self.measure_replay_outcome(),
            "hot" => self.measure_hot_outcome(),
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
}
