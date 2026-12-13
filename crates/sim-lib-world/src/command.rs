// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use sim_kernel::{
    AbiVersion, Args, Callable, Cx, Datum, Error, Export, Lib, LibManifest, LibTarget, Linker,
    LoadCx, Object, ObjectCompat, Result, Symbol, Value, Version,
};

use crate::canary;
use crate::command_steps::{
    RetainedGrant, compose, envelope_args, eval_error, load_receipt, publish, refusal,
    retained_grant,
};
pub(crate) use crate::command_steps::{recorded_lines, render};
use crate::deliver;
use crate::grant::ModelDomainGrant;
use crate::observe;
use crate::plan::{self, View};
use crate::product::Declaration;
use crate::query;
use crate::release;
use crate::seal;
use crate::seal_compile;
use crate::service;
use crate::succeed;
use crate::{
    WorldError, WorldProduct, author, bind, closures, conduct, constructors, converge, domains,
    effects, evidence, fixed, fresh, grades, journal, land, manifest, operate, promote, qualify,
    recover, schedule, surfaces, transact, transfer, universe, work,
};

/// CLI verb contributed by this loaded library.
pub const WORLD_VERB: &str = "world";

/// Model-domain load that realized this command library.
///
/// The provider, loader, and artifact identify the typed installation of
/// this trusted compiled library. They are recorded on the command receipt.
/// They are not a projection result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelDomainLoad {
    /// Model provider site that owned the load.
    pub provider: String,
    /// Loader kind that realized the trusted artifact.
    pub loader: String,
    /// Artifact symbol registered with that loader.
    pub artifact: String,
}

/// Loadable read-only `sim world` command library.
#[derive(Clone)]
pub struct WorldCommandLib {
    product: WorldProduct,
    load: Option<ModelDomainLoad>,
    /// Admission for `load`. It stays with this library, so a later call
    /// re-reads the same owner.
    grant: Option<Arc<ModelDomainGrant>>,
}

impl WorldCommandLib {
    /// Constructs the command library with the qualified bundled providers.
    pub fn new() -> std::result::Result<Self, crate::WorldError> {
        Ok(Self {
            product: WorldProduct::bundled()?,
            load: None,
            grant: None,
        })
    }

    /// Constructs the command library after a model-domain loader realized it.
    ///
    /// # Errors
    /// Returns an error when the bundled providers fail to qualify, or when
    /// `load` is not the qualified provider, loader, and artifact.
    pub fn for_model_load(load: ModelDomainLoad) -> std::result::Result<Self, crate::WorldError> {
        crate::grant::require_qualified_model_load(&load)?;
        let grant = Arc::new(ModelDomainGrant::issue(load.clone())?);
        Ok(Self {
            product: WorldProduct::bundled()?,
            load: Some(load),
            grant: Some(grant),
        })
    }

    /// Loads caller declarations and records `load` on the same command path.
    ///
    /// # Errors
    /// Returns an error when `load` omits a field or a declaration is rejected.
    pub fn declared(
        load: ModelDomainLoad,
        declarations: Vec<Declaration>,
    ) -> std::result::Result<Self, crate::WorldError> {
        require_load_field("provider", &load.provider)?;
        require_load_field("loader", &load.loader)?;
        require_load_field("artifact", &load.artifact)?;
        let grant = Arc::new(ModelDomainGrant::issue(load.clone())?);
        Ok(Self {
            product: WorldProduct::declared(declarations)?,
            load: Some(load),
            grant: Some(grant),
        })
    }

    /// Runs one argument list through the same dispatch as the loaded entry.
    ///
    /// # Errors
    /// Returns the entrypoint refusal or evaluation error.
    pub(crate) fn run(&self, argv: &[String]) -> std::result::Result<Datum, crate::WorldError> {
        if !maintains_owner(argv) {
            admit_load(self.grant.as_deref())?;
        }
        let entry = WorldEntrypoint {
            product: self.product.clone(),
            load: self.load.clone(),
            grant: self.grant.clone(),
        };
        match entry
            .dispatch(argv)
            .map_err(|error| crate::WorldError::Qualification(error.to_string()))?
        {
            Outcome::Value(value) => Ok(value),
            Outcome::Refused { reason, .. } => Err(crate::WorldError::Qualification(reason)),
            Outcome::OverCeiling { command, .. } => Err(crate::WorldError::Qualification(format!(
                "over ceiling: {command}"
            ))),
        }
    }
}

/// Runs the loaded fresh command and retains that export for the next catalog.
///
/// The next catalog reads this note beside the construction specimen. This
/// does not derive a seal.
///
/// # Errors
///
/// Returns the fresh-command refusal.
pub fn run_fresh_command(
    export: &str,
    change: &str,
) -> std::result::Result<Datum, crate::WorldError> {
    let command = WorldCommandLib::new()?;
    command.run(&[
        "sim".to_owned(),
        "fresh".to_owned(),
        export.to_owned(),
        change.to_owned(),
    ])
}

fn maintains_owner(argv: &[String]) -> bool {
    argv.len() == 2
        && matches!(
            argv.get(1).map(String::as_str),
            Some("replace" | "drop-owner" | "reopen")
        )
}

fn admit_load(grant: Option<&ModelDomainGrant>) -> std::result::Result<(), crate::WorldError> {
    if let Some(grant) = grant {
        grant.admit()?;
    }
    Ok(())
}

fn require_load_field(name: &str, value: &str) -> std::result::Result<(), crate::WorldError> {
    if value.is_empty() {
        return Err(crate::WorldError::Qualification(format!(
            "model load {name} is empty"
        )));
    }
    Ok(())
}

impl Lib for WorldCommandLib {
    fn manifest(&self) -> LibManifest {
        LibManifest {
            id: Symbol::qualified("lib", "world-command"),
            version: Version(env!("CARGO_PKG_VERSION").into()),
            abi: AbiVersion { major: 0, minor: 1 },
            target: LibTarget::HostRegistered,
            requires: Vec::new(),
            capabilities: Vec::new(),
            exports: vec![Export::Function {
                symbol: sim_run_core::cli_main_entrypoint_symbol(WORLD_VERB),
                function_id: None,
            }],
        }
    }

    fn load(&self, cx: &mut LoadCx, linker: &mut Linker<'_>) -> Result<()> {
        linker.function_value(
            sim_run_core::cli_main_entrypoint_symbol(WORLD_VERB),
            cx.factory().opaque(Arc::new(WorldEntrypoint {
                product: self.product.clone(),
                load: self.load.clone(),
                grant: self.grant.clone(),
            }))?,
        )?;
        Ok(())
    }
}

#[derive(Clone)]
struct WorldEntrypoint {
    product: WorldProduct,
    load: Option<ModelDomainLoad>,
    grant: Option<Arc<ModelDomainGrant>>,
}

impl Object for WorldEntrypoint {
    fn display(&self, _: &mut Cx) -> Result<String> {
        Ok("cli/main/world".into())
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl ObjectCompat for WorldEntrypoint {
    fn as_callable(&self) -> Option<&dyn Callable> {
        Some(self)
    }
}

impl Callable for WorldEntrypoint {
    fn call(&self, cx: &mut Cx, args: Args) -> Result<Value> {
        let argv = envelope_args(cx, args.values().first())?;
        if !maintains_owner(&argv) {
            admit_load(self.grant.as_deref())
                .map_err(|error| Error::Eval(crate::grant::refusal_reason(&error)))?;
        }
        if argv.get(1).map(String::as_str) == Some("compose") {
            let load = self.load.clone().ok_or_else(|| {
                Error::Eval("world compose requires a model-domain load".to_owned())
            })?;
            let mut grant = ModelDomainGrant::issue(load).map_err(eval_error)?;
            compose(&self.product, &mut grant, &argv[2..], USAGE)?;
            return cx.factory().bool(true);
        }
        self.finish(cx, self.dispatch(&argv)?)
    }
}

enum Outcome {
    Value(Datum),
    Refused { call: String, reason: String },
    OverCeiling { value: Datum, command: &'static str },
}

impl WorldEntrypoint {
    fn dispatch(&self, argv: &[String]) -> Result<Outcome> {
        match argv.get(1).map(String::as_str) {
            Some("project") if argv.len() == 5 => {
                self.project_outcome(&argv[2], &argv[3], &argv[4])
            }
            Some("diff") if argv.len() == 6 => self
                .product
                .diff(
                    &argv[2],
                    &argv[3],
                    Datum::String(argv[4].clone()),
                    Datum::String(argv[5].clone()),
                )
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("why") if argv.len() == 4 && argv[2] == "evidence" => evidence::run(&argv[3])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("why") if argv.len() == 4 => self
                .product
                .why(&argv[2], &argv[3])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("revoke") if argv.len() == 2 => self.revoke_outcome(),
            Some("replace" | "drop-owner" | "reopen") if argv.len() == 2 => {
                match retained_grant(self.grant.as_deref(), argv[1].as_str())? {
                    RetainedGrant::Refused { call, reason } => {
                        Ok(Outcome::Refused { call, reason })
                    }
                    RetainedGrant::Value(value) => Ok(Outcome::Value(value)),
                }
            }
            Some("read-only") if argv.len() == 2 => Ok(Outcome::Value(self.read_only_value())),
            Some("measure") if argv.len() == 3 => match argv[2].as_str() {
                "status" => self.measure_status_outcome(),
                "why" => self.measure_outcome(),
                "plan" => self.measure_plan_outcome(),
                "seal" => self.measure_seal_outcome(),
                "stop" => self.measure_stop_outcome(),
                "cleanup" => self.measure_cleanup_outcome(),
                "missed" => self.measure_missed_outcome(),
                _ => Ok(Outcome::Refused {
                    call: "usage".to_owned(),
                    reason: "usage".to_owned(),
                }),
            },
            Some("seal") => self.seal_command(&argv[2..], false),
            Some("universe") => self.seal_command(&argv[2..], true),
            Some("seal-diff") => self.seal_diff_command(&argv[2..]),
            Some("assay") if argv.len() == 2 => self.assay_outcome(),
            Some("snapshot") if argv.len() == 4 => observe::snapshot_document(&argv[2], &argv[3])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("snapshot-diff") if argv.len() == 5 => {
                observe::diff_documents(&argv[2], &argv[3], &argv[4])
                    .map(Outcome::Value)
                    .map_err(eval_error)
            }
            Some("service") if argv.len() == 4 => service::snapshot(&argv[2], &argv[3])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("service-plan") if argv.len() == 3 => service::plan_catalog(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("service-plan") if argv.len() == 5 => {
                service::plan_one(&argv[2], &argv[3], &argv[4])
                    .map(Outcome::Value)
                    .map_err(eval_error)
            }
            Some("release-plan") if argv.len() == 3 => release::plan_catalog(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("release-plan") if argv.len() == 5 => {
                release::plan_one(&argv[2], &argv[3], &argv[4])
                    .map(Outcome::Value)
                    .map_err(eval_error)
            }
            Some("release-status") if argv.len() == 3 => release::status(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("release-why") if argv.len() == 4 => release::why(&argv[2], &argv[3])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("deliver") if matches!(argv.len(), 3 | 4) => deliver::command(&argv[2..])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("deliver") if argv.len() == 5 => deliver::one(&argv[2], &argv[3], &argv[4])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("deliver-status") if matches!(argv.len(), 3 | 4) => {
                deliver::status(&argv[2], argv.get(3).map(String::as_str))
                    .map(Outcome::Value)
                    .map_err(eval_error)
            }
            Some("deliver-why") if matches!(argv.len(), 4 | 5) => {
                deliver::why(&argv[2], &argv[3], argv.get(4).map(String::as_str))
                    .map(Outcome::Value)
                    .map_err(eval_error)
            }
            Some("canary") if argv.len() == 6 => {
                canary::run(&argv[2], &argv[3], &argv[4], &argv[5], "issued")
                    .map(Outcome::Value)
                    .map_err(eval_error)
            }
            Some("canary") if argv.len() == 7 => {
                canary::run(&argv[2], &argv[3], &argv[4], &argv[5], &argv[6])
                    .map(Outcome::Value)
                    .map_err(eval_error)
            }
            Some("qualify") if argv.len() == 3 => qualify::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("schedule") if argv.len() == 3 => schedule::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("converge") if matches!(argv.len(), 3 | 4) => converge::command(&argv[2..])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("fixed") if argv.len() == 3 => {
                fixed::run(&argv[2]).map(Outcome::Value).map_err(eval_error)
            }
            Some("transact") if argv.len() == 3 => transact::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("land") if matches!(argv.len(), 3 | 4) => land::run_args(&argv[2..])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("recover") if matches!(argv.len(), 3 | 4) => recover::command(&argv[2..])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("manifest") if argv.len() == 3 => manifest::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("promote") if argv.len() == 3 => promote::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("bind") if argv.len() == 3 => {
                bind::run(&argv[2]).map(Outcome::Value).map_err(eval_error)
            }
            Some("source") if argv.len() == 3 => universe::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("surfaces") if argv.len() == 3 => surfaces::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("closures") if argv.len() == 3 => closures::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("constructors") if argv.len() == 3 => constructors::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("domains") if argv.len() == 3 => domains::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("grades") if argv.len() == 3 => grades::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("effects") if argv.len() == 3 => effects::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("journal") if argv.len() == 3 => journal::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("operate") if argv.len() == 3 => operate::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("conduct") if argv.len() == 3 => conduct::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("author") if argv.len() == 3 => author::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("work") if argv.len() == 3 => {
                work::run(&argv[2]).map(Outcome::Value).map_err(eval_error)
            }
            Some("fresh") if argv.len() == 4 => {
                let record = fresh::run(&argv[2], &argv[3]).map_err(eval_error)?;
                crate::completion::note_fresh_command(&argv[2], &argv[3]);
                Ok(Outcome::Value(record))
            }
            Some("retain") if argv.len() == 2 => succeed::begin_retention()
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("succeed") if argv.len() == 4 => succeed::retain_and_bind(&argv[2], &argv[3])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("transfer") if argv.len() == 3 => transfer::run(&argv[2])
                .map(Outcome::Value)
                .map_err(eval_error),
            Some("produce") if matches!(argv.len(), 3 | 4) => crate::product::protected::command(
                &self.product,
                &argv[2],
                argv.get(3).map(String::as_str).unwrap_or(""),
            )
            .map(Outcome::Value)
            .map_err(eval_error),
            Some("plan") => self.plan_outcome(&argv[2..]),
            _ => Ok(Outcome::Refused {
                call: "usage".to_owned(),
                reason: "usage".to_owned(),
            }),
        }
    }

    fn project_outcome(&self, kind: &str, fact: &str, value: &str) -> Result<Outcome> {
        match self
            .product
            .project(kind, fact, Datum::String(value.to_owned()), None)
        {
            Ok(projection) => Ok(Outcome::Value(projection.value)),
            Err(WorldError::UnsupportedPair { .. }) => Ok(Outcome::Refused {
                call: "project".to_owned(),
                reason: "unsupported-pair".to_owned(),
            }),
            Err(error) => Err(eval_error(error)),
        }
    }

    /// Selects revocation for this load. The library stays registered.
    fn revoke_outcome(&self) -> Result<Outcome> {
        let Some(grant) = &self.grant else {
            return Ok(Outcome::Refused {
                call: "revoke".to_owned(),
                reason: "model load is absent".to_owned(),
            });
        };
        grant.revoke().map_err(eval_error)?;
        Ok(Outcome::Refused {
            call: "revoke".to_owned(),
            reason: "revoked".to_owned(),
        })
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
        let measured = measured.map_err(eval_error)?;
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
        let measured = crate::stop_ack::measure_stop().map_err(eval_error)?;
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
            .map_err(eval_error)
    }

    fn measure_missed_outcome(&self) -> Result<Outcome> {
        let measured = crate::missed_beat::measure_missed().map_err(eval_error)?;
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
        seal_compile::run().map(Outcome::Value).map_err(eval_error)
    }

    fn seal_command(&self, args: &[String], universe: bool) -> Result<Outcome> {
        let parsed = match args {
            [] => Some((None, None)),
            [batch] => Some((Some(batch.as_str()), None)),
            [batch, target] => Some((Some(batch.as_str()), Some(target.as_str()))),
            _ => None,
        };
        let Some((batch, target)) = parsed else {
            return Ok(Outcome::Refused {
                call: "usage".to_owned(),
                reason: "usage".to_owned(),
            });
        };
        let value = if universe {
            seal::universe_admitted(batch, target)
        } else {
            seal::open_admitted(batch, target)
        };
        value.map(Outcome::Value).map_err(eval_error)
    }

    fn seal_diff_command(&self, args: &[String]) -> Result<Outcome> {
        let parsed = match args {
            [before, after] => Some((before.as_str(), after.as_str(), None)),
            [before, after, target] => {
                Some((before.as_str(), after.as_str(), Some(target.as_str())))
            }
            _ => None,
        };
        let Some((before, after, target)) = parsed else {
            return Ok(Outcome::Refused {
                call: "usage".to_owned(),
                reason: "usage".to_owned(),
            });
        };
        seal::diff_admitted(before, after, target)
            .map(Outcome::Value)
            .map_err(eval_error)
    }

    fn measure_plan_outcome(&self) -> Result<Outcome> {
        let measured = plan::measure().map_err(eval_error)?;
        if measured.within_ceiling {
            Ok(Outcome::Value(measured.record))
        } else {
            Ok(Outcome::OverCeiling {
                value: measured.record,
                command: "plan",
            })
        }
    }

    fn plan_outcome(&self, args: &[String]) -> Result<Outcome> {
        let admitted = |text: &str| text.starts_with("sim-world-plan-v1");
        let parsed = match args {
            [] => Some((View::Expression, None, None)),
            [text] if admitted(text) => Some((View::Expression, None, Some(text.as_str()))),
            [view] if view == "text" => Some((View::Text, None, None)),
            [view] if view == "card" => Some((View::Card, None, None)),
            [view, text] if view == "text" && admitted(text) => {
                Some((View::Text, None, Some(text.as_str())))
            }
            [view, text] if view == "card" && admitted(text) => {
                Some((View::Card, None, Some(text.as_str())))
            }
            [view, token] if view == "text" => Some((View::Text, Some(token.as_str()), None)),
            [view, token] if view == "card" => Some((View::Card, Some(token.as_str()), None)),
            [text, token] if admitted(text) => {
                Some((View::Expression, Some(token.as_str()), Some(text.as_str())))
            }
            [token] => Some((View::Expression, Some(token.as_str()), None)),
            _ => None,
        };
        let Some((view, token, text)) = parsed else {
            return Ok(Outcome::Refused {
                call: "usage".to_owned(),
                reason: "usage".to_owned(),
            });
        };
        let opened = if let Some(text) = text {
            plan::open_admitted(text, view, token)
        } else {
            plan::open(view, token)
        };
        opened.map(Outcome::Value).map_err(eval_error)
    }

    fn assay_outcome(&self) -> Result<Outcome> {
        crate::assay::observe()
            .map(|observation| Outcome::Value(crate::assay::observation_record(&observation)))
            .map_err(eval_error)
    }

    fn read_only_value(&self) -> Datum {
        let manifest = WorldCommandLib {
            product: self.product.clone(),
            load: self.load.clone(),
            grant: self.grant.clone(),
        }
        .manifest();
        query::read_only_record(
            self.product.effect_calls(),
            &manifest.capabilities,
            &manifest.requires,
        )
    }

    fn finish(&self, cx: &mut Cx, outcome: Outcome) -> Result<Value> {
        match outcome {
            Outcome::Value(value) => {
                self.emit(&value);
                cx.factory().bool(true)
            }
            Outcome::OverCeiling { value, command } => {
                self.emit(&value);
                Err(Error::Eval(match command {
                    "stop" => "world stop acknowledgement p95 exceeded 1 s".to_owned(),
                    "missed" => "world missed-beat classification p95 exceeded 30 s".to_owned(),
                    _ => format!("world cached {command} p95 exceeded 200 ms"),
                }))
            }
            Outcome::Refused { call, reason } => {
                publish(&refusal(&call, &reason));
                let detail = if reason == "usage" {
                    USAGE.to_owned()
                } else {
                    format!("world refused {call}: {reason}")
                };
                Err(Error::Eval(detail))
            }
        }
    }

    fn emit(&self, value: &Datum) {
        publish(value);
        if let Some(load) = &self.load {
            publish(&load_receipt(load));
        }
    }
}

const USAGE: &str = "usage: sim world project KIND FACT VALUE | diff KIND FACT BEFORE AFTER | why CONCLUSION FACT | compose STEPS | read-only | replace | drop-owner | reopen | measure status | measure why | measure plan | measure seal | measure stop | measure cleanup | measure missed | assay | plan [text|card] [CONTINUATION] | snapshot DOCUMENT SELECTOR | snapshot-diff BEFORE AFTER SELECTOR | service REALIZATION SELECTOR | service-plan REALIZATION [SELECTOR DESIRED] | release-plan REALIZATION [SELECTOR DESIRED] | release-status REALIZATION | release-why REALIZATION SELECTOR | deliver REALIZATION [SELECTOR DESIRED] | deliver-status REALIZATION [VIEW] | deliver-why REALIZATION SELECTOR [VIEW] | canary REALIZATION SOURCE DESTINATION PURPOSE [issued|spent] | conduct CASE | qualify CASE | schedule CASE | converge CASE | fixed CASE | transact CASE | land CASE [ROOT] | recover CASE | manifest CASE | promote CASE | bind CASE | journal CASE | operate CASE | author CASE | work CASE | fresh EXPORT CHANGE | retain | succeed EXPORT CHANGE | transfer DOCUMENT | produce INPUT [DEFECT] | seal [DOCUMENT [TARGET]] | universe [DOCUMENT [TARGET]] | seal-diff BEFORE AFTER [TARGET]";
#[cfg(test)]
#[path = "command_argv.rs"]
mod argv_dispatch;

#[cfg(test)]
#[path = "command_currentness.rs"]
mod currentness;

#[cfg(test)]
#[doc = "Runs one shipped argument list through the loaded entrypoint."]
pub(crate) use argv_dispatch::dispatch_argv;
