// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Succession datum for one closed export and one later change.
//!
//! `selection` is the change text. `begin` is one line of the export's
//! project, native token, and registry package lines. `closure` is the
//! caller's semantic closure when the export retains one, and this
//! binary's compiled closure when the caller retained no rows. The record prose
//! stays the canonical sentence. Completion reads these fields back.

use sim_kernel::{Datum, Symbol};

use super::{Change, Export, First};
use crate::query;

pub(super) fn write(
    export: &Export,
    change: &Change,
    first: &First,
    selection: &str,
    linux_token: &str,
    closed: &str,
) -> Datum {
    let begin = begin_line(export);
    let text = canonical(export, change, first, linux_token, closed);
    let input_ids = first
        .input_ids
        .iter()
        .cloned()
        .map(Datum::String)
        .collect::<Vec<_>>();
    let mut fields = vec![
        (Symbol::new("begin"), Datum::String(begin)),
        (Symbol::new("change"), Datum::String(change.id.clone())),
        (
            Symbol::new("change-id"),
            Datum::String(first.change_id.clone()),
        ),
        (Symbol::new("closed"), Datum::String(closed.to_owned())),
        (
            Symbol::new("converge-first"),
            query::count_datum(first.converge),
        ),
        (
            Symbol::new("converge-second"),
            query::count_datum(first.converge_second),
        ),
        (
            Symbol::new("deliver-first"),
            query::count_datum(first.deliver),
        ),
        (
            Symbol::new("deliver-second"),
            query::count_datum(first.deliver_second),
        ),
        (Symbol::new("effects"), query::count_datum(first.effects)),
        (Symbol::new("holds"), query::count_datum(first.holds)),
        (Symbol::new("input-ids"), Datum::Vector(input_ids)),
        (Symbol::new("land"), query::count_datum(first.land)),
        (Symbol::new("linux"), Datum::String(linux_token.to_owned())),
        (Symbol::new("observed"), query::count_datum(first.observed)),
        (
            Symbol::new("origin"),
            Datum::String(export.packages[0].origin.clone()),
        ),
        (
            Symbol::new("postimage"),
            Datum::String(first.postimage.clone()),
        ),
        (
            Symbol::new("preimage"),
            Datum::String(first.preimage.clone()),
        ),
        (
            Symbol::new("project"),
            Datum::String(export.project.clone()),
        ),
        (Symbol::new("proved"), query::count_datum(first.proved)),
        (Symbol::new("record"), Datum::String(text)),
        (
            Symbol::new("recovery"),
            Datum::String(first.recovery.to_owned()),
        ),
        (
            Symbol::new("recovery-reads"),
            query::count_datum(first.recovery_reads),
        ),
        (Symbol::new("resident"), Datum::Bool(true)),
        (Symbol::new("seal"), query::count_datum(first.seal)),
        (
            Symbol::new("selection"),
            Datum::String(selection.to_owned()),
        ),
        (
            Symbol::new("subprocesses"),
            query::count_datum(first.subprocesses),
        ),
    ];
    if let Some(head) = &export.head {
        let at = fields
            .iter()
            .position(|(name, _)| name.as_qualified_str() == "begin")
            .unwrap_or(fields.len());
        fields.insert(at, (Symbol::new("base-head"), Datum::String(head.clone())));
    }
    if !export.closure.is_empty() {
        let at = fields
            .iter()
            .position(|(name, _)| name.as_qualified_str() == "converge-first")
            .unwrap_or(fields.len());
        fields.insert(
            at,
            (
                Symbol::new("closure"),
                Datum::String(export.closure.clone()),
            ),
        );
    }
    Datum::Node {
        tag: Symbol::qualified("world", "succession-v1"),
        fields,
    }
}

fn begin_line(export: &Export) -> String {
    let mut parts = Vec::with_capacity(export.packages.len() + 2);
    parts.push(format!("project {}", export.project));
    if export.linux {
        parts.push("linux native".to_owned());
    }
    for package in &export.packages {
        parts.push(format!(
            "package {} {} {}",
            package.name, package.version, package.origin
        ));
    }
    parts.join("; ")
}

fn canonical(
    export: &Export,
    change: &Change,
    first: &First,
    linux_token: &str,
    closed: &str,
) -> String {
    [
        format!("change {}", change.id),
        format!("project {}", export.project),
        format!("origin {}", export.packages[0].origin),
        "warm false".to_owned(),
        "fixture-change false".to_owned(),
        format!("observed {}", first.observed),
        format!("proved {}", first.proved),
        format!("seal {}", first.seal),
        format!("converge-first {}", first.converge),
        format!("converge-second {}", first.converge_second),
        format!("land {}", first.land),
        format!("deliver-first {}", first.deliver),
        format!("deliver-second {}", first.deliver_second),
        format!("recovery {}", first.recovery),
        format!("recovery-reads {}", first.recovery_reads),
        format!("holds {}", first.holds),
        format!("linux {linux_token}"),
        format!("closed {closed}"),
        format!("preimage {}", first.preimage),
        format!("postimage {}", first.postimage),
    ]
    .join("; ")
}
