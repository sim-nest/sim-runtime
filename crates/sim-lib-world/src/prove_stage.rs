// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stage-one and cold-stage proof commands.
//!
//! `stage-one` reviews the oracle, freezes the baseline, and runs the
//! mutant refusals. `cold-stage` runs the loaded cold comparison with
//! reuse disabled and then runs its mutant refusals.

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

/// Reviews the oracle and freezes stage one, then refuses each mutant.
///
/// # Errors
/// Returns an error when the freeze or any mutant refusal fails.
pub(super) fn stage_one_for(occurrence: &str) -> Result<Datum, WorldError> {
    if occurrence.is_empty() {
        return Err(WorldError::Qualification("occurrence".to_owned()));
    }
    let stage = crate::stage_one::execute_for(occurrence)?;
    crate::stage_one::copied_prediction_is_refused("affected conclusion/01")?;
    crate::stage_one::same_role_is_refused()?;
    crate::stage_one::unreviewed_freeze_is_refused()?;
    crate::stage_one::short_bound_is_refused(10_000, 9_499, 7_000)?;
    crate::stage_one::swapped_set_is_refused()?;
    Ok(node(
        "stage-one-v1",
        vec![
            ("author", text(&stage.author)),
            ("copied", text("refused")),
            ("d1", count(stage.d1)),
            ("d2", count(stage.d2)),
            ("d4", count(stage.d4)),
            ("denominator", count(stage.denominator)),
            ("freeze", text("refused")),
            ("frozen", Datum::Bool(stage.frozen)),
            ("occurrence", text(occurrence)),
            ("reviewer", text(&stage.reviewer)),
            ("roles", text("refused")),
            ("short-bound", text("refused")),
            ("subject", text(&stage.subject)),
            ("swapped", text("refused")),
        ],
    ))
}

/// Runs the loaded cold comparison and its mutant refusals.
///
/// # Errors
/// Returns an error when the comparison or any mutant refusal fails.
pub(super) fn cold_stage_for(occurrence: &str) -> Result<Datum, WorldError> {
    if occurrence.is_empty() {
        return Err(WorldError::Qualification("occurrence".to_owned()));
    }
    let stage = crate::cold_stage::execute_for(occurrence)?;
    crate::cold_stage::scripted_receipt_is_refused("conclusion/01")?;
    crate::cold_stage::contradictory_basis_is_false_reuse()?;
    Ok(node(
        "cold-stage-v1",
        vec![
            ("basis", text("refused")),
            ("d1", count(stage.d1)),
            ("d2", count(stage.d2)),
            ("d4", count(stage.d4)),
            ("denominator", count(stage.denominator)),
            ("false-reuse", count(stage.false_reuse)),
            ("occurrence", text(occurrence)),
            ("reuse-disabled", Datum::Bool(stage.reuse_disabled)),
            ("scripted", text("refused")),
        ],
    ))
}

fn node(name: &str, fields: Vec<(&str, Datum)>) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", name),
        fields: fields
            .into_iter()
            .map(|(name, value)| (Symbol::new(name), value))
            .collect(),
    }
}

fn text(value: &str) -> Datum {
    Datum::String(value.to_owned())
}

fn count(value: u64) -> Datum {
    query::count_datum(value)
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    use super::super::ProveCommandLib;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    fn node<'a>(value: &'a Datum, tag: &str) -> &'a [(sim_kernel::Symbol, Datum)] {
        let Datum::Node {
            tag: found, fields, ..
        } = value
        else {
            panic!("not a node");
        };
        assert_eq!(found.as_qualified_str(), tag);
        fields
    }

    fn number(value: &Datum, tag: &str, name: &str) -> u64 {
        for (field, inner) in node(value, tag) {
            if field.to_string() == name {
                let Datum::Number(number) = inner else {
                    panic!("{name} is not a number");
                };
                return number.canonical.parse().expect(name);
            }
        }
        panic!("missing {name}");
    }

    fn text_field(value: &Datum, tag: &str, name: &str) -> String {
        for (field, inner) in node(value, tag) {
            if field.to_string() == name {
                let Datum::String(text) = inner else {
                    panic!("{name} is not text");
                };
                return text.clone();
            }
        }
        panic!("missing {name}");
    }

    fn flag(value: &Datum, tag: &str, name: &str) -> bool {
        for (field, inner) in node(value, tag) {
            if field.to_string() == name {
                let Datum::Bool(flag) = inner else {
                    panic!("{name} is not a flag");
                };
                return *flag;
            }
        }
        panic!("missing {name}");
    }

    #[test]
    fn the_stage_one_command_freezes_the_reviewed_oracle() {
        let missing = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "stage-one"]))
            .expect_err("missing occurrence");
        assert!(missing.to_string().contains("occurrence"));
        let datum = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "stage-one", "pine-glow-9"]))
            .expect("stage one");
        assert_eq!(
            text_field(&datum, "world/stage-one-v1", "occurrence"),
            "pine-glow-9"
        );
        assert_eq!(number(&datum, "world/stage-one-v1", "denominator"), 40);
        assert_eq!(number(&datum, "world/stage-one-v1", "d1"), 10_000);
        assert_eq!(number(&datum, "world/stage-one-v1", "d2"), 9_500);
        assert_eq!(number(&datum, "world/stage-one-v1", "d4"), 7_000);
        assert!(flag(&datum, "world/stage-one-v1", "frozen"));
        assert_eq!(
            text_field(&datum, "world/stage-one-v1", "copied"),
            "refused"
        );
        assert_eq!(text_field(&datum, "world/stage-one-v1", "roles"), "refused");
        assert_eq!(
            text_field(&datum, "world/stage-one-v1", "freeze"),
            "refused"
        );
        assert_eq!(
            text_field(&datum, "world/stage-one-v1", "short-bound"),
            "refused"
        );
        assert_eq!(
            text_field(&datum, "world/stage-one-v1", "swapped"),
            "refused"
        );
        assert_ne!(
            text_field(&datum, "world/stage-one-v1", "author"),
            text_field(&datum, "world/stage-one-v1", "reviewer")
        );
        let error = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "run",
                "stage-one",
                "sim-world-proof-view-v1",
            ]))
            .expect_err("view");
        assert!(error.to_string().contains("usage"));
    }

    #[test]
    fn the_cold_stage_command_keeps_reuse_disabled() {
        let missing = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "cold-stage"]))
            .expect_err("missing occurrence");
        assert!(missing.to_string().contains("occurrence"));
        let datum = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "cold-stage", "pine-glow-9"]))
            .expect("cold stage");
        assert_eq!(
            text_field(&datum, "world/cold-stage-v1", "occurrence"),
            "pine-glow-9"
        );
        assert_eq!(number(&datum, "world/cold-stage-v1", "denominator"), 29);
        assert_eq!(number(&datum, "world/cold-stage-v1", "false-reuse"), 0);
        assert_eq!(number(&datum, "world/cold-stage-v1", "d1"), 10_000);
        assert_eq!(number(&datum, "world/cold-stage-v1", "d2"), 9_500);
        assert_eq!(number(&datum, "world/cold-stage-v1", "d4"), 7_000);
        assert!(flag(&datum, "world/cold-stage-v1", "reuse-disabled"));
        assert_eq!(
            text_field(&datum, "world/cold-stage-v1", "scripted"),
            "refused"
        );
        assert_eq!(
            text_field(&datum, "world/cold-stage-v1", "basis"),
            "refused"
        );
        let error = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "run",
                "cold-stage",
                "sim-world-proof-view-v1",
            ]))
            .expect_err("view");
        assert!(error.to_string().contains("usage"));
    }
}
