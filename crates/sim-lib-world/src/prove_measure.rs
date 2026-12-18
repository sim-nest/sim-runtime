// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wall-clock samples of two shipped proof commands.
//!
//! `measure proof` times the loaded `proof` run. The timer starts immediately
//! before that run and stops when it returns. The run executes every assay
//! conclusion on the baseline and on each frozen delta, then exports the proof.
//! `measure cold` times the shipped `cold-stage` command the same way. Each
//! record keeps elapsed-ms and that command's own fields. Neither record has
//! a ceiling. Neither enters `derive_completion` and neither clears support 9.

use std::time::Instant;

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

/// One cold assay sample.
pub(super) struct MeasuredProof {
    /// Rendered measurement the loaded command returns.
    pub(super) record: Datum,
}

/// Times one shipped cold assay.
///
/// # Errors
/// Returns an error when the assay does not return a resident proof, the
/// denominator is empty, or the execution count disagrees with that proof.
pub(super) fn measure_cold_proof() -> Result<MeasuredProof, WorldError> {
    let started = Instant::now();
    let proof = crate::prove::run("proof", None)?;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let fields = proof_fields(&proof)?;
    let counts = Counts {
        elapsed_ms,
        denominator: number_field(fields, "denominator")?,
        executed: number_field(fields, "executed")?,
        requests: number_field(fields, "requests")?,
        edges: number_field(fields, "edges")?,
        owner_commands: number_field(fields, "owner-commands")?,
        failures: vector_len(fields, "failures")?,
        effects: number_field(fields, "effects")?,
        subprocesses: number_field(fields, "subprocesses")?,
        resident: bool_field(fields, "resident")?,
    };
    if counts.denominator == 0 || counts.requests == 0 {
        return Err(fault("cold proof did not run"));
    }
    if counts.executed.checked_add(counts.failures) != Some(counts.denominator) {
        return Err(fault("cold proof execution count drifted"));
    }
    if !counts.resident {
        return Err(fault("cold proof was not resident"));
    }
    Ok(MeasuredProof {
        record: record(&counts),
    })
}

struct Counts {
    elapsed_ms: u64,
    denominator: u64,
    executed: u64,
    requests: u64,
    edges: u64,
    owner_commands: u64,
    failures: u64,
    effects: u64,
    subprocesses: u64,
    resident: bool,
}

fn record(counts: &Counts) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "proof-measure-v1"),
        fields: vec![
            (Symbol::new("command"), Datum::String("proof".to_owned())),
            (
                Symbol::new("denominator"),
                query::count_datum(counts.denominator),
            ),
            (Symbol::new("executed"), query::count_datum(counts.executed)),
            (Symbol::new("requests"), query::count_datum(counts.requests)),
            (Symbol::new("edges"), query::count_datum(counts.edges)),
            (
                Symbol::new("owner-commands"),
                query::count_datum(counts.owner_commands),
            ),
            (Symbol::new("failures"), query::count_datum(counts.failures)),
            (
                Symbol::new("elapsed-ms"),
                query::count_datum(counts.elapsed_ms),
            ),
            (Symbol::new("effects"), query::count_datum(counts.effects)),
            (
                Symbol::new("subprocesses"),
                query::count_datum(counts.subprocesses),
            ),
            (Symbol::new("resident"), Datum::Bool(counts.resident)),
        ],
    }
}

fn proof_fields(proof: &Datum) -> Result<&[(Symbol, Datum)], WorldError> {
    let Datum::Node { tag, fields } = proof else {
        return Err(fault("cold proof is not a record"));
    };
    if tag.as_qualified_str() != "prove/proof-v1" {
        return Err(fault("cold proof record moved"));
    }
    Ok(fields)
}

fn field<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Result<&'a Datum, WorldError> {
    fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
        .ok_or_else(|| fault("cold proof field missing"))
}

fn number_field(fields: &[(Symbol, Datum)], name: &str) -> Result<u64, WorldError> {
    let Datum::Number(value) = field(fields, name)? else {
        return Err(fault("cold proof field is not a count"));
    };
    value
        .canonical
        .parse()
        .map_err(|_| fault("cold proof field is not a count"))
}

fn bool_field(fields: &[(Symbol, Datum)], name: &str) -> Result<bool, WorldError> {
    let Datum::Bool(value) = field(fields, name)? else {
        return Err(fault("cold proof field is not a flag"));
    };
    Ok(*value)
}

fn vector_len(fields: &[(Symbol, Datum)], name: &str) -> Result<u64, WorldError> {
    let Datum::Vector(values) = field(fields, name)? else {
        return Err(fault("cold proof failures"));
    };
    u64::try_from(values.len()).map_err(|_| fault("cold proof failures"))
}

fn fault(text: &str) -> WorldError {
    WorldError::Qualification(text.to_owned())
}

/// Occurrence bound into the timed cold-stage command.
const COLD_OCCURRENCE: &str = "measure-cold";

/// Times one shipped cold-stage command.
///
/// The timer starts immediately before that command and stops when it
/// returns. The record keeps elapsed-ms and the stage's own fields. It has
/// no ceiling. It does not enter `derive_completion` and it does not clear
/// support 9.
///
/// # Errors
/// Returns an error when the stage command fails or its record moves.
pub(super) fn measure_cold_stage() -> Result<MeasuredProof, WorldError> {
    let command = crate::ProveCommandLib::new();
    let started = Instant::now();
    let stage = command.run(&[
        "prove".to_owned(),
        "run".to_owned(),
        "cold-stage".to_owned(),
        COLD_OCCURRENCE.to_owned(),
    ])?;
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let fields = stage_fields(&stage)?;
    let occurrence = text_field(fields, "occurrence")?;
    if occurrence != COLD_OCCURRENCE {
        return Err(fault("cold stage occurrence moved"));
    }
    let stage_row = ColdStageRow {
        elapsed_ms,
        occurrence,
        denominator: number_field(fields, "denominator")?,
        d1: number_field(fields, "d1")?,
        d2: number_field(fields, "d2")?,
        d4: number_field(fields, "d4")?,
        false_reuse: number_field(fields, "false-reuse")?,
        reuse_disabled: bool_field(fields, "reuse-disabled")?,
        scripted: text_field(fields, "scripted")?,
        basis: text_field(fields, "basis")?,
    };
    Ok(MeasuredProof {
        record: cold_record(&stage_row),
    })
}

struct ColdStageRow<'a> {
    elapsed_ms: u64,
    occurrence: &'a str,
    denominator: u64,
    d1: u64,
    d2: u64,
    d4: u64,
    false_reuse: u64,
    reuse_disabled: bool,
    scripted: &'a str,
    basis: &'a str,
}

fn cold_record(stage: &ColdStageRow<'_>) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "cold-measure-v1"),
        fields: vec![
            (Symbol::new("command"), Datum::String("cold".to_owned())),
            (
                Symbol::new("occurrence"),
                Datum::String(stage.occurrence.to_owned()),
            ),
            (
                Symbol::new("denominator"),
                query::count_datum(stage.denominator),
            ),
            (Symbol::new("d1"), query::count_datum(stage.d1)),
            (Symbol::new("d2"), query::count_datum(stage.d2)),
            (Symbol::new("d4"), query::count_datum(stage.d4)),
            (
                Symbol::new("false-reuse"),
                query::count_datum(stage.false_reuse),
            ),
            (
                Symbol::new("reuse-disabled"),
                Datum::Bool(stage.reuse_disabled),
            ),
            (
                Symbol::new("scripted"),
                Datum::String(stage.scripted.to_owned()),
            ),
            (Symbol::new("basis"), Datum::String(stage.basis.to_owned())),
            (
                Symbol::new("elapsed-ms"),
                query::count_datum(stage.elapsed_ms),
            ),
        ],
    }
}

fn stage_fields(stage: &Datum) -> Result<&[(Symbol, Datum)], WorldError> {
    let Datum::Node { tag, fields } = stage else {
        return Err(fault("cold stage is not a record"));
    };
    if tag.as_qualified_str() != "world/cold-stage-v1" {
        return Err(fault("cold stage record moved"));
    }
    Ok(fields)
}

fn text_field<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Result<&'a str, WorldError> {
    let Datum::String(value) = field(fields, name)? else {
        return Err(fault("cold stage field is not text"));
    };
    Ok(value)
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    #[test]
    fn measure_proof_uses_the_shipped_command() {
        let command = crate::WorldCommandLib::new().expect("command");
        let measured = crate::command::dispatch_argv(
            &command,
            &["sim".to_owned(), "measure".to_owned(), "proof".to_owned()],
        )
        .unwrap_or_else(|error| panic!("proof dispatch: {error}"));
        let fields = node(&measured, "world/proof-measure-v1");
        assert!(
            fields
                .iter()
                .all(|(symbol, _)| !symbol.as_qualified_str().starts_with("ceiling"))
        );
        assert_eq!(text(fields, "command"), "proof");
        let denominator = count(fields, "denominator");
        let executed = count(fields, "executed");
        let failures = count(fields, "failures");
        assert!(denominator > 0, "cold proof denominator was empty");
        assert!(count(fields, "requests") > 0, "cold proof made no requests");
        assert_eq!(executed.checked_add(failures), Some(denominator));
        assert!(flag(fields, "resident"));
        let elapsed = count(fields, "elapsed-ms");
        eprintln!("elapsed-ms {elapsed}");
    }

    #[test]
    fn measure_cold_uses_the_shipped_command() {
        let command = crate::WorldCommandLib::new().expect("command");
        let measured = crate::command::dispatch_argv(
            &command,
            &["sim".to_owned(), "measure".to_owned(), "cold".to_owned()],
        )
        .unwrap_or_else(|error| panic!("cold dispatch: {error}"));
        let fields = node(&measured, "world/cold-measure-v1");
        assert!(
            fields
                .iter()
                .all(|(symbol, _)| !symbol.as_qualified_str().starts_with("ceiling"))
        );
        assert_eq!(text(fields, "command"), "cold");
        assert_eq!(text(fields, "occurrence"), "measure-cold");
        assert_eq!(count(fields, "denominator"), 29);
        assert_eq!(count(fields, "false-reuse"), 0);
        assert_eq!(count(fields, "d1"), 10_000);
        assert_eq!(count(fields, "d2"), 9_500);
        assert_eq!(count(fields, "d4"), 7_000);
        assert!(flag(fields, "reuse-disabled"));
        assert_eq!(text(fields, "scripted"), "refused");
        assert_eq!(text(fields, "basis"), "refused");
        let elapsed = count(fields, "elapsed-ms");
        eprintln!("elapsed-ms {elapsed}");
    }

    fn node<'a>(value: &'a Datum, tag: &str) -> &'a [(sim_kernel::Symbol, Datum)] {
        let Datum::Node { tag: found, fields } = value else {
            panic!("proof record is not a node: {value:?}");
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

    fn field<'a>(fields: &'a [(sim_kernel::Symbol, Datum)], name: &str) -> &'a Datum {
        fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == name)
            .map(|(_, value)| value)
            .unwrap_or_else(|| panic!("missing {name}"))
    }
}
