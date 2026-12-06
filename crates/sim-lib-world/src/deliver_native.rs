// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Zero-work native delivery after one native catalog qualification.
//!
//! The fixed record does not read a service batch. It is a gap until
//! `deliver native` has produced a delivery record.

#[cfg(test)]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use sim_kernel::{Datum, Symbol};

use crate::product::DISCLOSURE_FACT;
use crate::query;

static SEEN: AtomicBool = AtomicBool::new(false);

pub(super) fn note_native_catalog(record: &Datum) {
    if tag_of(record) == "world/deliver-v1" {
        SEEN.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
static FORCE_CATALOG_SEEN: Mutex<Option<bool>> = Mutex::new(None);

#[cfg(test)]
pub(super) fn force_catalog_seen(value: Option<bool>) {
    *FORCE_CATALOG_SEEN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = value;
}

pub(super) fn native_catalog_seen() -> bool {
    #[cfg(test)]
    if let Some(forced) = *FORCE_CATALOG_SEEN
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
    {
        return forced;
    }
    SEEN.load(Ordering::SeqCst)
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

fn tag_of(record: &Datum) -> String {
    match record {
        Datum::Node { tag, .. } => tag.as_qualified_str(),
        _ => String::new(),
    }
}

fn string(value: &str) -> Datum {
    Datum::String(value.to_owned())
}
