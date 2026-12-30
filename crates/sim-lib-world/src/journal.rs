// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loaded journal command.
//!
//! One compare opens one execution and runs `rebuild` and `rebuild_report`.
//! Equal results are the same computation. Replay exports that journal's
//! stored state and reopens it on a second instance. A later or concurrent
//! identical case returns that record. A private value is refused before
//! the reservation.

use std::cell::{Cell, RefCell};

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

#[path = "journal_drive.rs"]
mod drive;
#[path = "journal_memory.rs"]
mod memory;
#[path = "journal_replay.rs"]
mod replay;

/// Cold replay of one hundred thousand semantic records.
pub(crate) use replay::measure_cold_replay;

const MARKERS: &[&str] = &[
    "bo-private",
    "docs/private",
    "/home/",
    "private-material:",
    "sim-private/",
];

thread_local! {
    static CALLS: Cell<u64> = const { Cell::new(0) };
    static EXPORT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Drops the journal export captured on this thread.
///
/// A retained export also drops this thread's phase-union admission.
/// An empty clear leaves that admission in place.
pub(crate) fn clear_export() {
    let dropped = EXPORT.with(|slot| slot.borrow_mut().take());
    if dropped.is_some() {
        crate::prove::retire_union_admission();
    }
}

/// Takes the journal export captured by the loaded replay command.
pub(crate) fn take_export() -> Option<String> {
    EXPORT.with(|slot| slot.borrow_mut().take())
}

fn note_export(export: &str) {
    if export.is_empty() {
        return;
    }
    EXPORT.with(|slot| *slot.borrow_mut() = Some(export.to_owned()));
}

/// Runs one named journal case through the published rebuild pair.
///
/// # Errors
/// Returns an error when the journal record cannot be represented.
pub(crate) fn run(case: &str) -> Result<Datum, WorldError> {
    observed(case).map(|(record, _)| record)
}

/// The native succession retains the replay and its own export in one append.
/// The loaded command returns the same replay value as the portable caller.
pub(crate) fn command(case: &str) -> Result<Datum, WorldError> {
    let (record, export) = observed(case)?;
    if !export.is_empty() {
        let rows = export_record(&export)
            .ok_or_else(|| WorldError::Qualification("journal-export".into()))?;
        crate::stage_one::note_records_if_open(&[&record, &rows])?;
    }
    Ok(record)
}

fn observed(case: &str) -> Result<(Datum, String), WorldError> {
    note_call();
    if leaked(case) {
        return Ok((gap("", "private-leakage", 0, 0), String::new()));
    }
    if !known(case) {
        return Ok((gap(case, "unknown-case", 0, 0), String::new()));
    }
    let (record, export) = match memory::claim(case) {
        memory::Reservation::Ready { record, export } => (record, export),
        memory::Reservation::Mine(claim) => {
            let (record, export) = receive(canonical_case(case))?;
            claim.commit(&record, &export);
            (record, export)
        }
    };
    note_export(&export);
    Ok((record, export))
}

fn export_record(export: &str) -> Option<Datum> {
    let mut lines = export.lines();
    let header = lines.next().filter(|line| *line == "journal-export-v1")?;
    let subject = lines.next()?.strip_prefix("subject ")?;
    let object = lines.next()?.strip_prefix("object ")?;
    let telemetry = lines.next_back()?.strip_prefix("telemetry ")?;
    let entries: Vec<_> = lines
        .map(|line| line.starts_with("entry ").then(|| string(line)))
        .collect::<Option<_>>()?;
    if entries.is_empty() {
        return None;
    }
    Some(Datum::Node {
        tag: Symbol::qualified("world", "journal-export-v1"),
        fields: vec![
            (Symbol::new("entries"), Datum::Vector(entries)),
            (Symbol::new("header"), string(header)),
            (Symbol::new("object"), string(object)),
            (Symbol::new("subject"), string(subject)),
            (Symbol::new("telemetry"), string(telemetry)),
        ],
    })
}

/// Journal-command entries on this thread, including a retained record.
#[cfg(test)]
pub(crate) fn calls_on_this_thread() -> u64 {
    CALLS.with(Cell::get)
}

fn note_call() {
    CALLS.with(|calls| calls.set(calls.get().saturating_add(1)));
}

fn known(case: &str) -> bool {
    matches!(case, "compare" | "replay") || cfg!(test) && case == "journal-memory-race"
}

fn canonical_case(case: &str) -> &str {
    #[cfg(test)]
    if case == "journal-memory-race" {
        return "compare";
    }
    case
}

fn receive(case: &str) -> Result<(Datum, String), WorldError> {
    if case == "replay" {
        let reopened = replay::reopen()?;
        let export = reopened.export.clone();
        return Ok((replay_record(&reopened), export));
    }
    if case != "compare" {
        return Ok((gap(case, "unknown-case", 0, 0), String::new()));
    }
    let compared = drive::compare()?;
    Ok((
        gap(case, compared.reason, compared.records, 2),
        String::new(),
    ))
}

fn replay_record(reopened: &replay::Reopened) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "journal-replay-v1"),
        fields: vec![
            (Symbol::new("case"), string("replay")),
            (Symbol::new("corrupt"), string(reopened.corrupt)),
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("head"), string(reopened.head)),
            (Symbol::new("reason"), string(reopened.reason)),
            (Symbol::new("records"), query::count_datum(reopened.records)),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

fn gap(case: &str, reason: &str, records: u64, invokes: u64) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "journal-gap-v1"),
        fields: vec![
            (Symbol::new("case"), string(shown(case))),
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("evidence"), string(shown(&records.to_string()))),
            (Symbol::new("invokes"), query::count_datum(invokes)),
            (Symbol::new("reason"), string(shown(reason))),
            (Symbol::new("records"), query::count_datum(records)),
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
