// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loaded landing command.
//!
//! Each case runs the published landing once. A later or concurrent identical
//! case returns that record. A foreign edit survives the landing. An
//! already-true replay does not move the branch. Rollback restores the exact
//! commit. A generated region refuses another actor. A cached answer stays
//! current until the head moves. Status names the tip and a missing
//! repository. A private value is refused before the reservation.

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

#[path = "land_checkout.rs"]
mod checkout;
#[path = "land_drive.rs"]
mod drive;
#[path = "land_memory.rs"]
mod memory;

#[cfg(test)]
pub(crate) use drive::intent_token;

/// The change id the foreign postimage accepts.
#[cfg(test)]
pub(crate) fn accepted_change() -> Option<String> {
    drive::foreign_postimage()
        .ok()
        .map(|bytes| checkout::bound_change(&bytes))
}

/// The change id bound to `postimage` when no succession is selected.
pub(crate) fn bound_change(postimage: &[u8]) -> String {
    checkout::bound_change(postimage)
}

/// Raw SHA-256 of the bytes a landing records as `postimage-sha256`.
pub(crate) fn postimage_digest(bytes: &[u8]) -> String {
    checkout::postimage_digest(bytes)
}

/// Postimage bytes authorized by this project, selector, and edit token.
pub(crate) fn authorized_postimage(project: &str, selector: &str, edit: &str) -> Option<Vec<u8>> {
    drive::authorized_postimage(project, selector, edit).ok()
}

const MARKERS: &[&str] = &[
    "bo-private",
    "docs/private",
    "/home/",
    "private-material:",
    "sim-private/",
];

/// Runs one named landing case, or `checkout` against one worktree.
///
/// # Errors
/// Returns an error when the landing record cannot be represented.
pub(crate) fn run_args(args: &[String]) -> Result<Datum, WorldError> {
    let record = match args {
        [case] => run(case),
        [case, root] if case == "provision" => checkout::provision_record(root),
        [case, root] if case == "checkout" => checkout::perform(root),
        [case, root, change] if case == "checkout" => named_checkout(root, change),
        [case, _] => Ok(gap(case, "unknown-case", "")),
        _ => Ok(gap("", "unknown-case", "")),
    };
    let (record, written) = match record {
        Ok(record) => crate::stage_one::note_with_log(record)?,
        Err(error) => return Err(error),
    };
    retain_checkout_read(&record, written.as_deref());
    Ok(record)
}

/// A checkout names its committed original, or refuses a change that cannot.
///
/// The two-argument checkout stays the historical record. An invalid third
/// argument is a gap and does not land.
fn named_checkout(root: &str, change: &str) -> Result<Datum, WorldError> {
    if !crate::converge::caller_journal::change_id(change) {
        return Ok(gap("checkout", "native-unretained", ""));
    }
    checkout::perform_for(root, Some(change))
}

fn retain_checkout_read(record: &Datum, written: Option<&str>) {
    let Datum::Node { tag, fields } = record else {
        return;
    };
    if tag.as_qualified_str() != "world/land-checkout-v1" {
        return;
    }
    let Some(head) = field_text(fields, "head") else {
        return;
    };
    let Some(observed) = field_text(fields, "observed-sha256") else {
        return;
    };
    crate::completion::retain_land_read(head, observed, written);
}

fn field_text<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Option<&'a str> {
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        let Datum::String(text) = value else {
            return None;
        };
        if found.replace(text.as_str()).is_some() {
            return None;
        }
    }
    found
}

/// Runs one named model landing case.
///
/// # Errors
/// Returns an error when the landing record cannot be represented.
pub(crate) fn run(case: &str) -> Result<Datum, WorldError> {
    if leaked(case) {
        return Ok(gap("", "private-leakage", ""));
    }
    if !known(case) {
        return Ok(gap(case, "unknown-case", ""));
    }
    let claim = match memory::claim(case) {
        memory::Reservation::Ready(found) => return Ok(found),
        memory::Reservation::Mine(claim) => claim,
    };
    let rendered = receive(canonical_case(case));
    claim.commit(&rendered);
    Ok(rendered)
}

fn known(case: &str) -> bool {
    matches!(
        case,
        "foreign" | "replay" | "recover" | "generated" | "cache" | "status"
    ) || cfg!(test) && case == "land-memory-race"
}

/// Maps the reservation-race case onto the already-true replay.
///
/// The race key is not a second landing law. Tests use it so two calls of
/// the loaded command share one landing record.
fn canonical_case(case: &str) -> &str {
    #[cfg(test)]
    if case == "land-memory-race" {
        return "replay";
    }
    case
}

fn receive(case: &str) -> Datum {
    let law = match case {
        "foreign" => drive::foreign(),
        "replay" => drive::replay(),
        "recover" => drive::recover(),
        "generated" => drive::generated(),
        "cache" => drive::cache(),
        "status" => drive::status(),
        _ => return gap(case, "unknown-case", ""),
    };
    match law {
        Ok(law) => success(case, &law),
        Err(fault) => gap(case, fault.code(), ""),
    }
}

fn success(case: &str, law: &drive::Law) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "land-v1"),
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
        tag: Symbol::qualified("world", "land-gap-v1"),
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
