// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wall-clock sample of one shipped cold assay.
//!
//! The timer starts immediately before the loaded `proof` run and stops
//! when that run returns. The run executes every assay conclusion on the
//! baseline and on each frozen delta, then exports the proof. This record
//! keeps elapsed-ms and the proof's own counts. It has no ceiling. It does
//! not enter `derive_completion` and it does not clear support 9.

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
