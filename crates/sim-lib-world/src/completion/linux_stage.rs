// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stage-one and cold-stage records the native seal reads.
//!
//! Support 6 is the reviewed oracle and the loaded cold comparison.
//! The records come from those commands. A missing record, a second
//! record, or a threshold miss is the same gap. This check does not
//! run the comparison itself.

use sim_kernel::{Datum, Symbol};

use super::super::CompletionGap;

/// Refuses a native bundle that lacks one passing stage-one record and
/// one passing cold-stage record.
pub(super) fn support(stage_one: &[&Datum], cold_stage: &[&Datum], gaps: &mut Vec<CompletionGap>) {
    if !stage_one_ok(stage_one) || !cold_stage_ok(cold_stage) {
        gaps.push(CompletionGap {
            claim: 6,
            reason: "support-6".to_owned(),
        });
    }
}

fn stage_one_ok(records: &[&Datum]) -> bool {
    let Some(fields) = one(records, "world/stage-one-v1") else {
        return false;
    };
    number_is(fields, "denominator", 40)
        && number_is(fields, "d1", 10_000)
        && number_at_least(fields, "d2", 9_500)
        && number_at_least(fields, "d4", 7_000)
        && flag_is(fields, "frozen", true)
        && distinct_text(fields, "author", "reviewer")
        && text_present(fields, "subject")
        && text_is(fields, "copied", "refused")
        && text_is(fields, "roles", "refused")
        && text_is(fields, "freeze", "refused")
        && text_is(fields, "short-bound", "refused")
        && text_is(fields, "swapped", "refused")
}

fn cold_stage_ok(records: &[&Datum]) -> bool {
    let Some(fields) = one(records, "world/cold-stage-v1") else {
        return false;
    };
    number_is(fields, "denominator", 29)
        && number_is(fields, "false-reuse", 0)
        && number_is(fields, "d1", 10_000)
        && number_at_least(fields, "d2", 9_500)
        && number_at_least(fields, "d4", 7_000)
        && flag_is(fields, "reuse-disabled", true)
        && text_is(fields, "scripted", "refused")
        && text_is(fields, "basis", "refused")
}

fn one<'a>(records: &[&'a Datum], tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    if records.len() != 1 {
        return None;
    }
    match records[0] {
        Datum::Node {
            tag: found, fields, ..
        } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

fn text_is(fields: &[(Symbol, Datum)], name: &str, expected: &str) -> bool {
    string_field(fields, name).as_deref() == Some(expected)
}

fn text_present(fields: &[(Symbol, Datum)], name: &str) -> bool {
    string_field(fields, name).is_some_and(|value| !value.is_empty())
}

fn distinct_text(fields: &[(Symbol, Datum)], left: &str, right: &str) -> bool {
    match (string_field(fields, left), string_field(fields, right)) {
        (Some(left), Some(right)) => !left.is_empty() && !right.is_empty() && left != right,
        _ => false,
    }
}

fn number_is(fields: &[(Symbol, Datum)], name: &str, expected: u64) -> bool {
    number_field(fields, name) == Some(expected)
}

fn number_at_least(fields: &[(Symbol, Datum)], name: &str, floor: u64) -> bool {
    number_field(fields, name).is_some_and(|value| value >= floor)
}

fn flag_is(fields: &[(Symbol, Datum)], name: &str, expected: bool) -> bool {
    match field(fields, name) {
        Some(Datum::Bool(value)) => *value == expected,
        _ => false,
    }
}

fn string_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name) {
        Some(Datum::String(value)) => Some(value.clone()),
        _ => None,
    }
}

fn number_field(fields: &[(Symbol, Datum)], name: &str) -> Option<u64> {
    match field(fields, name) {
        Some(Datum::Number(value)) => value.canonical.parse().ok(),
        _ => None,
    }
}

fn field<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Option<&'a Datum> {
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(value);
    }
    found
}
