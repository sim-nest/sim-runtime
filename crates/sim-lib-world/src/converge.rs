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
    if leaked(case) {
        return Ok(gap("", "private-leakage", ""));
    }
    if !known(case) {
        return Ok(gap(case, "unknown-case", ""));
    }
    if case == "native" && !memory::has_ready_other("native") {
        return Ok(native_record(false));
    }
    let claim = match memory::claim(case) {
        memory::Reservation::Ready(found) => return Ok(found),
        memory::Reservation::Mine(claim) => claim,
    };
    let rendered = receive(canonical_case(case));
    if !durable_commit(case, &rendered) {
        return Ok(gap(case, "native-unretained", ""));
    }
    claim.commit(&rendered);
    Ok(rendered)
}

/// Records a committed law for a later process.
///
/// A native case and a gap write nothing. A failed record is not retained.
fn durable_commit(case: &str, rendered: &Datum) -> bool {
    if case == "native" {
        return true;
    }
    match rendered {
        Datum::Node { tag, .. } if tag.as_qualified_str() == "world/converge-v1" => {
            native_store::note_committed("converge", canonical_case(case))
        }
        _ => true,
    }
}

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

fn receive(case: &str) -> Datum {
    if case == "native" {
        return native_record(true);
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
        Ok(law) => success(case, &law),
        Err(fault) => gap(case, fault.code(), ""),
    }
}

/// A native case records zero work only after another revision is committed.
///
/// It does not call a revision law. An early native case is a gap and is
/// not retained, so a later committed revision can still open the fixed point.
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
        tag: Symbol::qualified("world", "converge-v1"),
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
