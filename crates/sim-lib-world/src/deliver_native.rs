// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Zero-work native delivery after one native catalog qualification.
//!
//! The fixed record does not read a service batch. It is a gap until
//! `deliver native` has produced a delivery record.

use std::sync::atomic::{AtomicBool, Ordering};

use sim_kernel::{Datum, Symbol};

use crate::product::DISCLOSURE_FACT;
use crate::query;

static SEEN: AtomicBool = AtomicBool::new(false);

pub(super) fn note_native_catalog(record: &Datum) -> bool {
    if tag_of(record) != "world/deliver-v1" {
        return true;
    }
    if !crate::converge::native_store::note_prepared("deliver", "native") {
        return false;
    }
    if !crate::converge::caller_journal::publish("deliver", "native", None) {
        return false;
    }
    if !crate::converge::native_store::note_finished("deliver", "native") {
        return false;
    }
    SEEN.store(true, Ordering::SeqCst);
    true
}

pub(super) fn unretained_gap() -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "deliver-gap-v1"),
        fields: vec![
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("realization"), string("native")),
            (Symbol::new("reason"), string("native-unretained")),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("selector"), string("")),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

#[cfg(test)]
thread_local! {
    static FORCE_UNSEEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn force_catalog_unseen(value: bool) {
    FORCE_UNSEEN.set(value);
}

pub(super) fn native_catalog_seen() -> bool {
    #[cfg(test)]
    if FORCE_UNSEEN.get() {
        return false;
    }
    SEEN.load(Ordering::SeqCst)
        || (crate::converge::caller_journal::owns("deliver", "native", None)
            && crate::converge::native_store::has_committed("deliver", "native"))
}

pub(super) fn fixed_record(ready: bool) -> Datum {
    if !ready {
        return Datum::Node {
            tag: Symbol::qualified("world", "deliver-gap-v1"),
            fields: vec![
                (Symbol::new("effects"), query::count_datum(0)),
                (Symbol::new("realization"), string("native")),
                (Symbol::new("reason"), string("native-uncommitted")),
                (Symbol::new("resident"), Datum::Bool(true)),
                (Symbol::new("selector"), string("")),
                (Symbol::new("subprocesses"), query::count_datum(0)),
            ],
        };
    }
    Datum::Node {
        tag: Symbol::qualified("world", "deliver-v1"),
        fields: vec![
            (Symbol::new("actions"), Datum::Vector(Vec::new())),
            (Symbol::new("disclosure"), string(DISCLOSURE_FACT)),
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("noop"), Datum::Bool(true)),
            (Symbol::new("realization"), string("native")),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

/// The change-scoped record already published by the matching writer.
///
/// `native-fixed` reads the native catalog's change, not the unscoped
/// marker. A different change stays a gap. No change needs both the
/// law-only journal head and the marker. The marker alone is not zero work.
pub(super) fn retained(realization: &str, change: Option<&str>) -> Option<Datum> {
    let id = change?;
    if !crate::converge::caller_journal::change_id(id) {
        return Some(caller_gap(realization, "native-unretained"));
    }
    if realization == "native-fixed" {
        let ready = crate::converge::caller_journal::owns("deliver", "native", Some(id));
        return Some(if ready {
            retained_record("native")
        } else {
            caller_gap("native", "native-uncommitted")
        });
    }
    if crate::converge::caller_journal::owns("deliver", realization, Some(id)) {
        return Some(retained_record(realization));
    }
    None
}

/// Publishes the delivery the caller selected.
///
/// A call with no change does not write a second key. The native catalog
/// publishes the law-only key after the marker commits. A gap is not a
/// commit. The native-fixed reader does not publish its own key.
pub(super) fn publish_caller(realization: &str, change: Option<&str>, record: &Datum) -> bool {
    let Some(id) = change else {
        return true;
    };
    if realization == "native-fixed" || tag_of(record) != "world/deliver-v1" {
        return true;
    }
    crate::converge::caller_journal::publish("deliver", realization, Some(id))
}

fn retained_record(realization: &str) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "deliver-v1"),
        fields: vec![
            (Symbol::new("actions"), Datum::Vector(Vec::new())),
            (Symbol::new("disclosure"), string(DISCLOSURE_FACT)),
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("noop"), Datum::Bool(true)),
            (Symbol::new("realization"), string(realization)),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

fn caller_gap(realization: &str, reason: &str) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "deliver-gap-v1"),
        fields: vec![
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("realization"), string(realization)),
            (Symbol::new("reason"), string(reason)),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("selector"), string("")),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

fn tag_of(record: &Datum) -> String {
    match record {
        Datum::Node { tag, .. } => tag.as_qualified_str(),
        _ => String::new(),
    }
}

fn string(value: &str) -> Datum {
    Datum::String(value.to_owned())
}
