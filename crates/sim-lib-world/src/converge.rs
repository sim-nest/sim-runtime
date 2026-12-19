// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loaded converge command.
//!
//! Each case runs the published revision once. A later or concurrent
//! identical case returns that record. A stop before commit keeps the
//! accepted revision. A changed input opens only the claims that read it.
//! An author cannot approve that author's own proposal. A private value is
//! refused before the reservation.

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

#[path = "caller_journal.rs"]
pub(crate) mod caller_journal;
#[path = "converge_drive.rs"]
mod drive;
#[path = "converge_memory.rs"]
mod memory;
#[path = "native_store.rs"]
pub(crate) mod native_store;

const MARKERS: &[&str] = &[
    "bo-private",
    "docs/private",
    "/home/",
    "private-material:",
    "sim-private/",
];

/// Runs one named converge case through the published revision.
///
/// # Errors
/// Returns an error when the revision record cannot be represented.
pub(crate) fn run(case: &str) -> Result<Datum, WorldError> {
    run_for(case, None)
}

/// Runs the command arguments after the converge verb.
///
/// The optional second argument is the selected change.
///
/// # Errors
/// Returns an error when the revision record cannot be represented.
pub(crate) fn command(argv: &[String]) -> Result<Datum, WorldError> {
    let Some(case) = argv.first() else {
        return crate::stage_one::note_if_open(gap("", "unknown-case", ""));
    };
    run_for(case, argv.get(1).map(String::as_str)).and_then(crate::stage_one::note_if_open)
}

fn run_for(case: &str, change: Option<&str>) -> Result<Datum, WorldError> {
    if leaked(case) || change.is_some_and(leaked) {
        return Ok(gap("", "private-leakage", ""));
    }
    if !known(case) {
        return Ok(gap(case, "unknown-case", ""));
    }
    if change.is_some_and(|id| !caller_journal::change_id(id)) {
        return Ok(gap(case, "native-unretained", ""));
    }
    if case == "native" && !native_original_owned(change) {
        return Ok(native_record(false, change));
    }
    let reserved = match change {
        Some(id) => format!("{case}\n{id}"),
        None => case.to_owned(),
    };
    let claim = match memory::claim(&reserved) {
        memory::Reservation::Ready(found) => return Ok(found),
        memory::Reservation::Mine(claim) => claim,
    };
    if case != "native" && caller_journal::owns("converge", canonical_case(case), change) {
        // The journal head already names this law, so this process does not publish.
        let rendered = receive(canonical_case(case), change);
        claim.commit(&rendered);
        return Ok(rendered);
    }
    let rendered = receive(canonical_case(case), change);
    if !durable_commit(case, change, &rendered) {
        return Ok(gap(case, "native-unretained", ""));
    }
    claim.commit(&rendered);
    Ok(rendered)
}

/// Records a committed law for a later process.
///
/// A native case and a gap write nothing. A failed record is not retained.
/// The selected change is part of the journal identity.
fn durable_commit(case: &str, change: Option<&str>, rendered: &Datum) -> bool {
    if case == "native" {
        return true;
    }
    match rendered {
        Datum::Node { tag, .. } if tag.as_qualified_str() == "world/converge-v1" => {
            let case = canonical_case(case);
            if !native_store::note_committed("converge", case) {
                return false;
            }
            stop_before_switch();
            let published = caller_journal::publish("converge", case, change);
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
        "preserve" | "invalidate" | "oscillate" | "parallel" | "honest" | "native"
    ) || cfg!(test) && case == "converge-memory-race"
}

/// Maps the reservation-race case onto the parallel law.
///
/// The race key is not a second revision law. Tests use it so two calls
/// of the loaded command share one revision record.
fn canonical_case(case: &str) -> &str {
    #[cfg(test)]
    if case == "converge-memory-race" {
        return "parallel";
    }
    case
}

fn receive(case: &str, change: Option<&str>) -> Datum {
    if case == "native" {
        return native_record(true, change);
    }
    let law = match case {
        "preserve" => drive::preserve(),
        "invalidate" => drive::invalidate(),
        "oscillate" => drive::oscillate(),
        "parallel" => drive::parallel(),
        "honest" => drive::honest(),
        _ => return gap(case, "unknown-case", ""),
    };
    match law {
        Ok(law) => success(case, &law, change),
        Err(fault) => gap(case, fault.code(), ""),
    }
}

/// A named native read asks for the preserve commit of that change.
///
/// An unnamed read still asks whether any unnamed revision law is owned.
/// A named preserve commit does not answer the unnamed question, and an
/// unnamed commit does not answer the named question.
fn native_original_owned(change: Option<&str>) -> bool {
    match change {
        Some(id) => caller_journal::owns("converge", "preserve", Some(id)),
        None => memory::other_law_owned("native"),
    }
}

/// A native case records zero work when its original revision is committed.
///
/// It does not call a revision law and it does not publish its own key.
/// A Ready slot left by an earlier call is not that commit. An early
/// native case, before the original is committed, is a gap. A named read
/// keeps that preserve commit on the result. An unnamed read has no commit
/// to name.
fn native_record(ready: bool, change: Option<&str>) -> Datum {
    if !ready {
        return gap("native", "native-uncommitted", "");
    }
    success(
        "native",
        &drive::Law {
            detail: "fixed".to_owned(),
            invokes: 0,
        },
        change,
    )
}

fn success(case: &str, law: &drive::Law, change: Option<&str>) -> Datum {
    let mut fields = vec![
        (Symbol::new("case"), string(shown(case))),
        (Symbol::new("detail"), string(shown(&law.detail))),
        (Symbol::new("effects"), query::count_datum(0)),
        (Symbol::new("invokes"), query::count_datum(law.invokes)),
        (Symbol::new("resident"), Datum::Bool(true)),
        (Symbol::new("subprocesses"), query::count_datum(0)),
    ];
    if let Some(id) = change {
        fields.push((Symbol::new("change"), string(shown(id))));
    }
    Datum::Node {
        tag: Symbol::qualified("world", "converge-v1"),
        fields,
    }
}

fn gap(case: &str, reason: &str, evidence: &str) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "converge-gap-v1"),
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
#[path = "converge_native_tests.rs"]
mod native_tests;
