// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loaded recovery command.
//!
//! Each case runs the published recovery once. A later or concurrent
//! identical case returns that record. An ambiguous observation requests
//! no effect. An unreconciled image is not resumed. Unresolved work and a
//! changed identity stop. A retryable failure admits one retry, and
//! exhaustion stops. Fresh lower-rank refinement is the only refiner
//! request. A private value is refused before the reservation.

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

#[path = "recover_drive.rs"]
mod drive;
#[path = "recover_memory.rs"]
mod memory;

const MARKERS: &[&str] = &[
    "bo-private",
    "docs/private",
    "/home/",
    "private-material:",
    "sim-private/",
];

/// Runs one named recovery case through the published model law.
///
/// # Errors
/// Returns an error when the recovery record cannot be represented.
pub(crate) fn run(case: &str) -> Result<Datum, WorldError> {
    run_for(case, None)
}

/// Runs the command arguments after the recover verb.
///
/// The optional second argument is the selected change.
///
/// # Errors
/// Returns an error when the recovery record cannot be represented.
pub(crate) fn command(argv: &[String]) -> Result<Datum, WorldError> {
    let Some(case) = argv.first() else {
        return crate::stage_one::note_if_open(gap("", "unknown-case", ""));
    };
    let record = match argv.get(1).map(String::as_str) {
        None => run(case),
        Some(id) => run_for(case, Some(id)),
    };
    record.and_then(crate::stage_one::note_if_open)
}

fn run_for(case: &str, change: Option<&str>) -> Result<Datum, WorldError> {
    if leaked(case) || change.is_some_and(leaked) {
        return Ok(gap("", "private-leakage", ""));
    }
    if !known(case) {
        return Ok(gap(case, "unknown-case", ""));
    }
    if change.is_some_and(|id| !crate::converge::caller_journal::change_id(id)) {
        return Ok(gap(case, "native-unretained", ""));
    }
    if case == "native" && change.is_some() {
        if !crate::converge::caller_journal::owns("deliver", "native", change) {
            return Ok(native_record(false));
        }
        let Some(bytes) =
            crate::converge::caller_journal::load_payload("deliver", "native", change)
        else {
            return Ok(gap("native", "payload-absent", ""));
        };
        return Ok(reopened(&bytes));
    }
    if case == "native" && !memory::has_ready_other("native") {
        return Ok(native_record(false));
    }
    let reserved = match change {
        Some(id) => format!("{case}\n{id}"),
        None => case.to_owned(),
    };
    let claim = match memory::claim(&reserved) {
        memory::Reservation::Ready(found) => return Ok(found),
        memory::Reservation::Mine(claim) => claim,
    };
    if case != "native"
        && crate::converge::caller_journal::owns("recover", canonical_case(case), change)
    {
        // The journal head already names this recovery, so this process does not publish.
        let rendered = receive(canonical_case(case));
        claim.commit(&rendered);
        return Ok(rendered);
    }
    let rendered = receive(canonical_case(case));
    if !durable_commit(case, change, &rendered) {
        return Ok(gap(case, "native-unretained", ""));
    }
    claim.commit(&rendered);
    Ok(rendered)
}

/// Records a committed recovery for a later process.
///
/// A native case and a gap write nothing. A failed record is not retained.
/// The selected change is part of the journal identity.
fn durable_commit(case: &str, change: Option<&str>, rendered: &Datum) -> bool {
    if case == "native" {
        return true;
    }
    match rendered {
        Datum::Node { tag, .. } if tag.as_qualified_str() == "world/recover-v1" => {
            let case = canonical_case(case);
            if !crate::converge::native_store::note_committed("recover", case) {
                return false;
            }
            stop_before_switch();
            let published = crate::converge::caller_journal::publish("recover", case, change);
            stop_after_switch(published);
            published
        }
        _ => true,
    }
}

#[cfg(test)]
fn stop_before_switch() {
    if std::env::var_os("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH").is_some() {
        std::process::exit(91);
    }
}

#[cfg(not(test))]
fn stop_before_switch() {}

#[cfg(test)]
fn stop_after_switch(published: bool) {
    if published && std::env::var_os("SIM_WORLD_NATIVE_EXIT_AFTER_SWITCH").is_some() {
        std::process::exit(91);
    }
}

#[cfg(not(test))]
fn stop_after_switch(_: bool) {}

fn known(case: &str) -> bool {
    matches!(
        case,
        "stop" | "admit" | "descent" | "image" | "plan" | "native"
    ) || cfg!(test) && case == "recover-memory-race"
}

/// Maps the reservation-race case onto the ambiguous stop.
///
/// The race key is not a second recovery law. Tests use it so two calls of
/// the loaded command share one recovery record.
fn canonical_case(case: &str) -> &str {
    #[cfg(test)]
    if case == "recover-memory-race" {
        return "stop";
    }
    case
}

fn receive(case: &str) -> Datum {
    if case == "native" {
        return native_record(true);
    }
    let law = match case {
        "stop" => drive::stop(),
        "admit" => drive::admit(),
        "descent" => drive::descent(),
        "image" => drive::image(),
        "plan" => drive::plan(),
        _ => return gap(case, "unknown-case", ""),
    };
    match law {
        Ok(law) => success(case, &law),
        Err(fault) => gap(case, fault.code(), ""),
    }
}

/// A native recovery records zero work only for its own journal commit.
///
/// It does not call a recovery law. Another recovery is a different
/// operation. An early native case is a gap and is not retained.
fn reopened(bytes: &[u8]) -> Datum {
    let body = match std::str::from_utf8(bytes) {
        Ok(text) => shown(text),
        Err(_) => bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
    };
    Datum::Node {
        tag: Symbol::qualified("world", "recover-v1"),
        fields: vec![
            (Symbol::new("case"), string("native")),
            (Symbol::new("detail"), string("fixed")),
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("invokes"), query::count_datum(0)),
            (Symbol::new("payload"), string(body)),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

fn native_record(ready: bool) -> Datum {
    if !ready {
        return gap("native", "native-uncommitted", "");
    }
    success(
        "native",
        &drive::Law {
            detail: "fixed".to_owned(),
            invokes: 0,
        },
    )
}

fn success(case: &str, law: &drive::Law) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "recover-v1"),
        fields: vec![
            (Symbol::new("case"), string(shown(case))),
            (Symbol::new("detail"), string(shown(&law.detail))),
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("invokes"), query::count_datum(law.invokes)),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

fn gap(case: &str, reason: &str, evidence: &str) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "recover-gap-v1"),
        fields: vec![
            (Symbol::new("case"), string(shown(case))),
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("evidence"), string(shown(evidence))),
            (Symbol::new("reason"), string(shown(reason))),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

fn leaked(value: &str) -> bool {
    MARKERS.iter().any(|marker| value.contains(marker))
}

fn shown(value: &str) -> String {
    if leaked(value) {
        String::new()
    } else {
        value.to_owned()
    }
}

fn string(value: impl Into<String>) -> Datum {
    Datum::String(value.into())
}

#[cfg(test)]
#[path = "recover_native_tests.rs"]
mod native_tests;
