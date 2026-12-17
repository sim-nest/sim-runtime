// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loadable `sim prove` command.

use std::sync::Arc;

use sim_kernel::{
    AbiVersion, Args, Callable, Cx, Datum, Error, Export, Expr, Lib, LibManifest, LibTarget,
    Linker, LoadCx, Object, ObjectCompat, Result, Symbol, Value, Version,
};

use crate::WorldError;
use crate::command::{self, ModelDomainLoad};
use crate::grant::ModelDomainGrant;
use crate::prove::{self, Measured};

#[path = "prove_change.rs"]
mod prove_change;
#[path = "prove_closure.rs"]
mod prove_closure;
#[path = "prove_cold.rs"]
mod prove_cold;
#[path = "prove_complete.rs"]
mod prove_complete;
#[path = "prove_custody.rs"]
mod prove_custody;
#[path = "prove_delivery.rs"]
mod prove_delivery;
#[path = "prove_fresh.rs"]
mod prove_fresh;
#[path = "prove_host.rs"]
mod prove_host;
#[path = "prove_image.rs"]
mod prove_image;
#[path = "prove_journal.rs"]
mod prove_journal;
#[path = "prove_observation.rs"]
mod prove_observation;
#[path = "prove_preserve.rs"]
mod prove_preserve;
#[path = "prove_profile.rs"]
mod prove_profile;
#[path = "prove_protected.rs"]
mod prove_protected;
#[path = "prove_quiet.rs"]
mod prove_quiet;
#[path = "prove_recover.rs"]
mod prove_recover;
#[path = "prove_refusal.rs"]
mod prove_refusal;
#[path = "prove_replay.rs"]
mod prove_replay;
#[path = "prove_review.rs"]
mod prove_review;
#[path = "prove_seal.rs"]
mod prove_seal;
#[path = "prove_second.rs"]
mod prove_second;
#[path = "prove_selection.rs"]
mod prove_selection;
#[path = "prove_stage.rs"]
mod prove_stage;
pub(crate) use prove_stage::cold_stage_record;
#[path = "prove_stop.rs"]
mod prove_stop;
#[path = "prove_subject.rs"]
mod prove_subject;
#[path = "prove_warm.rs"]
mod prove_warm;
#[path = "stage_evidence.rs"]
pub mod stage_evidence;

/// CLI verb contributed by this loaded library.
pub const PROVE_VERB: &str = "prove";

/// Check every claim in a partial specimen, including the ones whose owners
/// were never run. The protected-use labels in these fixtures carry no grant.
#[cfg(test)]
#[track_caller]
fn assert_claim_gaps(missing: &str, claims: std::ops::RangeInclusive<u8>, expected: &[u8]) {
    for claim in claims {
        let label = format!("claim {claim} claim-unproved");
        assert_eq!(
            missing.lines().any(|line| line == label),
            expected.contains(&claim),
            "{missing}"
        );
    }
}

/// Render a partial succession observation for claim-isolation tests.
#[cfg(test)]
fn render_succession_without_counts(mut record: Datum, omitted: &[&str]) -> String {
    let Datum::Node { tag, fields } = &mut record else {
        panic!("expected a succession record");
    };
    assert_eq!(tag.as_qualified_str(), "world/succession-v1");
    for &count in omitted {
        let index = fields
            .iter()
            .position(|(name, _)| name.as_qualified_str() == count)
            .unwrap_or_else(|| panic!("missing succession count {count}"));
        assert!(
            matches!(fields.remove(index).1, Datum::Number(_)),
            "{count}"
        );
    }
    crate::command::render(&record)
}

/// Loadable proof command library.
#[derive(Clone)]
pub struct ProveCommandLib {
    load: Option<ModelDomainLoad>,
}

impl Default for ProveCommandLib {
    fn default() -> Self {
        Self::new()
    }
}

impl ProveCommandLib {
    /// Constructs the command library without a model-domain load receipt.
    #[must_use]
    pub fn new() -> Self {
        Self { load: None }
    }

    /// Constructs the command library after a model-domain loader realized it.
    ///
    /// # Errors
    /// Returns an error when `load` omits the provider, loader, or artifact.
    pub fn for_model_load(load: ModelDomainLoad) -> std::result::Result<Self, WorldError> {
        require_field("provider", &load.provider)?;
        require_field("loader", &load.loader)?;
        require_field("artifact", &load.artifact)?;
        Ok(Self { load: Some(load) })
    }

    /// Runs one argument list through the same dispatch as the loaded entry.
    ///
    /// # Errors
    /// Returns the entrypoint refusal or evaluation error.
    pub(crate) fn run(&self, argv: &[String]) -> std::result::Result<Datum, WorldError> {
        let entry = ProveEntrypoint {
            load: self.load.clone(),
        };
        match entry
            .dispatch(argv)
            .map_err(|error| WorldError::Qualification(error.to_string()))?
        {
            Outcome::Value(value) => Ok(value),
            Outcome::Refused { reason, .. } => Err(WorldError::Qualification(reason)),
            Outcome::OverCeiling { command, .. } => Err(WorldError::Qualification(format!(
                "over ceiling: {command}"
            ))),
        }
    }

    /// Joins one stage observation with this library cleanup hold and derives.
    ///
    /// The loaded prove command exposes this path. `derive_completion` stays
    /// pure. `pause` is silence on the selected cleanup flock after its sync.
    pub fn complete_native(
        selected: &crate::completion::SelectedRoadmap,
        state: &crate::completion::RebuiltExecution,
        evidence: &crate::completion::EvidenceCatalog,
        checks: &crate::completion::CheckerCatalog,
        transfers: &[crate::completion::AuthorityTransfer],
        stages: Option<&crate::completion::NativeStageProof>,
        pause: std::time::Duration,
    ) -> std::result::Result<crate::completion::CompletionSeal, Vec<crate::completion::CompletionGap>>
    {
        crate::completion::complete_native(
            selected, state, evidence, checks, transfers, stages, pause,
        )
    }
}

fn require_field(name: &str, value: &str) -> std::result::Result<(), WorldError> {
    if value.is_empty() {
        return Err(WorldError::Qualification(format!(
            "model load {name} is empty"
        )));
    }
    Ok(())
}

impl Lib for ProveCommandLib {
    fn manifest(&self) -> LibManifest {
        LibManifest {
            id: Symbol::qualified("lib", "prove-command"),
            version: Version(env!("CARGO_PKG_VERSION").into()),
            abi: AbiVersion { major: 0, minor: 1 },
            target: LibTarget::HostRegistered,
            requires: Vec::new(),
            capabilities: Vec::new(),
            exports: vec![Export::Function {
                symbol: sim_run_core::cli_main_entrypoint_symbol(PROVE_VERB),
                function_id: None,
            }],
        }
    }

    fn load(&self, cx: &mut LoadCx, linker: &mut Linker<'_>) -> Result<()> {
        linker.function_value(
            sim_run_core::cli_main_entrypoint_symbol(PROVE_VERB),
            cx.factory().opaque(Arc::new(ProveEntrypoint {
                load: self.load.clone(),
            }))?,
        )?;
        Ok(())
    }
}

#[derive(Clone)]
struct ProveEntrypoint {
    load: Option<ModelDomainLoad>,
}

impl Object for ProveEntrypoint {
    fn display(&self, _: &mut Cx) -> Result<String> {
        Ok("cli/main/prove".into())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl ObjectCompat for ProveEntrypoint {
    fn as_callable(&self) -> Option<&dyn Callable> {
        Some(self)
    }
}

impl Callable for ProveEntrypoint {
    fn call(&self, cx: &mut Cx, args: Args) -> Result<Value> {
        let argv = envelope_args(cx, args.values().first())?;
        if let Some(load) = &self.load {
            let grant = ModelDomainGrant::issue(load.clone()).map_err(eval_error)?;
            grant.admit().map_err(eval_error)?;
        }
        self.finish(cx, self.dispatch(&argv)?)
    }
}

enum Outcome {
    Value(Datum),
    Refused { call: String, reason: String },
    OverCeiling { value: Datum, command: &'static str },
}

impl ProveEntrypoint {
    fn dispatch(&self, argv: &[String]) -> Result<Outcome> {
        let outcome = match argv.get(1).map(String::as_str) {
            Some("plan") if argv.len() == 2 => prove::plan(None, None),
            Some("plan") if argv.len() >= 3 && is_view_segment(&argv[2]) => {
                let view = join_segments(&argv[2..]);
                prove::plan(None, Some(&view))
            }
            Some("plan") if argv.len() == 3 => prove::plan(Some(&argv[2]), None),
            Some("plan") if argv.len() >= 4 && is_view_segment(&argv[3]) => {
                let view = join_segments(&argv[3..]);
                prove::plan(Some(&argv[2]), Some(&view))
            }
            Some("catalog") if argv.len() == 3 => prove::catalog(&argv[2]),
            Some("catalog") if argv.len() == 4 => prove::catalog_with_source(&argv[2], &argv[3]),
            Some("run")
                if argv.get(2).map(String::as_str) == Some("stage-one") && argv.len() == 4 =>
            {
                if is_view_segment(&argv[3]) || argv[3].is_empty() {
                    return Ok(Outcome::Refused {
                        call: "stage-one".to_owned(),
                        reason: "usage".to_owned(),
                    });
                }
                prove_stage::stage_one_for(&argv[3])
            }
            Some("run") if argv.get(2).map(String::as_str) == Some("stage-one") => {
                return Ok(Outcome::Refused {
                    call: "stage-one".to_owned(),
                    reason: "occurrence".to_owned(),
                });
            }
            Some("run")
                if argv.get(2).map(String::as_str) == Some("cold-stage") && argv.len() == 4 =>
            {
                if is_view_segment(&argv[3]) || argv[3].is_empty() {
                    return Ok(Outcome::Refused {
                        call: "cold-stage".to_owned(),
                        reason: "usage".to_owned(),
                    });
                }
                prove_stage::cold_stage_for(&argv[3])
            }
            Some("run") if argv.get(2).map(String::as_str) == Some("cold-stage") => {
                return Ok(Outcome::Refused {
                    call: "cold-stage".to_owned(),
                    reason: "occurrence".to_owned(),
                });
            }
            Some("complete") if argv.len() == 3 => {
                if is_view_segment(&argv[2]) || argv[2].is_empty() {
                    return Ok(Outcome::Refused {
                        call: "complete".to_owned(),
                        reason: "usage".to_owned(),
                    });
                }
                prove_complete::complete_from(&argv[2])
            }
            Some("complete") => {
                return Ok(Outcome::Refused {
                    call: "complete".to_owned(),
                    reason: "occurrence".to_owned(),
                });
            }
            Some("run") if argv.len() == 3 => prove::run(&argv[2], None),
            Some("run") if argv.len() >= 4 && is_view_segment(&argv[3]) => {
                let view = join_segments(&argv[3..]);
                prove::run(&argv[2], Some(&view))
            }
            Some("run") if argv.len() == 4 => prove::run(&argv[2], Some(&argv[3])),
            Some("status") if argv.len() == 2 => prove::status(None),
            Some("status") if argv.len() >= 3 && is_view_segment(&argv[2]) => {
                let view = join_segments(&argv[2..]);
                prove::status(Some(&view))
            }
            Some("status") if argv.len() == 3 => prove::status(Some(&argv[2])),
            Some("why") if argv.len() == 4 => prove::why(&argv[2], &argv[3], None),
            Some("why") if argv.len() >= 5 && is_view_segment(&argv[4]) => {
                let view = join_segments(&argv[4..]);
                prove::why(&argv[2], &argv[3], Some(&view))
            }
            Some("why") if argv.len() == 5 => prove::why(&argv[2], &argv[3], Some(&argv[4])),
            Some("frontier") if argv.len() == 2 => prove::frontier(None),
            Some("frontier") if argv.len() >= 3 && is_view_segment(&argv[2]) => {
                let view = join_segments(&argv[2..]);
                prove::frontier(Some(&view))
            }
            Some("frontier") if argv.len() == 3 => prove::frontier_leaf(&argv[2], None),
            Some("frontier") if argv.len() >= 4 && is_view_segment(&argv[3]) => {
                let view = join_segments(&argv[3..]);
                prove::frontier_leaf(&argv[2], Some(&view))
            }
            Some("resume") if argv.len() == 3 => prove::resume(&argv[2], None),
            Some("resume") if argv.len() >= 4 && is_view_segment(&argv[3]) => {
                let view = join_segments(&argv[3..]);
                prove::resume(&argv[2], Some(&view))
            }
            Some("resume") if argv.len() == 4 => prove::resume(&argv[2], Some(&argv[3])),
            Some("measure") if argv.len() == 3 && matches!(argv[2].as_str(), "status" | "why") => {
                return measured(&argv[2], prove::measure(&argv[2]).map_err(eval_error)?);
            }
            _ => {
                return Ok(Outcome::Refused {
                    call: "usage".to_owned(),
                    reason: "usage".to_owned(),
                });
            }
        };
        outcome.map(Outcome::Value).map_err(eval_error)
    }

    fn finish(&self, cx: &mut Cx, outcome: Outcome) -> Result<Value> {
        match outcome {
            Outcome::Value(value) => {
                self.emit(&value);
                cx.factory().bool(true)
            }
            Outcome::OverCeiling { value, command } => {
                self.emit(&value);
                Err(Error::Eval(format!(
                    "prove cached {command} p95 exceeded 200 ms"
                )))
            }
            Outcome::Refused { call, reason } => {
                println!("{}", command::render(&refusal(&call, &reason)));
                let detail = if reason == "usage" {
                    USAGE.to_owned()
                } else {
                    format!("prove refused {call}: {reason}")
                };
                Err(Error::Eval(detail))
            }
        }
    }

    fn emit(&self, value: &Datum) {
        println!("{}", command::render(value));
        if let Some(load) = &self.load {
            println!("{}", command::render(&load_receipt(load)));
        }
    }
}

fn measured(command: &str, measured: Measured) -> Result<Outcome> {
    if measured.within_ceiling {
        Ok(Outcome::Value(measured.record))
    } else {
        let command = match command {
            "status" => "status",
            "why" => "why",
            _ => "query",
        };
        Ok(Outcome::OverCeiling {
            value: measured.record,
            command,
        })
    }
}

const UNION_VIEW_HEADER: &str = "sim-world-portable-union-v1";
const PROOF_VIEW_HEADER: &str = "sim-world-proof-view-v1";

fn is_view_segment(text: &str) -> bool {
    text.starts_with(UNION_VIEW_HEADER) || text.starts_with(PROOF_VIEW_HEADER)
}

/// Concatenates one logical view. The first segment carries the header.
/// Later segments add no separator, so the admitted body stays intact when
/// the caller keeps each segment inside one host argument.
fn join_segments(segments: &[String]) -> String {
    let mut joined = String::with_capacity(segments.iter().map(String::len).sum());
    for segment in segments {
        joined.push_str(segment);
    }
    joined
}

fn refusal(call: &str, reason: &str) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("prove", "refusal-v1"),
        fields: vec![
            (Symbol::new("call"), Datum::String(call.to_owned())),
            (Symbol::new("reason"), Datum::String(reason.to_owned())),
        ],
    }
}

fn load_receipt(load: &ModelDomainLoad) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("prove", "load-receipt-v1"),
        fields: vec![
            (
                Symbol::new("provider"),
                Datum::String(load.provider.clone()),
            ),
            (Symbol::new("loader"), Datum::String(load.loader.clone())),
            (
                Symbol::new("artifact"),
                Datum::String(load.artifact.clone()),
            ),
        ],
    }
}

fn eval_error(error: WorldError) -> Error {
    Error::Eval(error.to_string())
}

fn envelope_args(cx: &mut Cx, envelope: Option<&Value>) -> Result<Vec<String>> {
    let envelope = envelope.ok_or_else(|| Error::Eval("missing prove envelope".into()))?;
    let table = envelope
        .object()
        .as_table_impl()
        .ok_or_else(|| Error::Eval("prove envelope is not a table".into()))?;
    let value = table.get(cx, Symbol::new("args"))?;
    let Expr::List(values) = value.object().as_expr(cx)? else {
        return Err(Error::Eval("prove args are not a list".into()));
    };
    values
        .into_iter()
        .map(|value| match value {
            Expr::String(value) => Ok(value),
            _ => Err(Error::Eval("prove arg is not a string".into())),
        })
        .collect()
}

const USAGE: &str = "usage: sim prove plan [CONTINUATION|VIEW] [VIEW] | catalog RELEASES | run cold|proof|stage-one OCCURRENCE|cold-stage OCCURRENCE|D1|D2|D3|D4|D5|D6 [VIEW] | complete EVIDENCE | status [VIEW] | why DELTA LEAF [VIEW] | frontier [LEAF|VIEW] [VIEW] | resume CONTINUATION [VIEW] | measure status|why";
