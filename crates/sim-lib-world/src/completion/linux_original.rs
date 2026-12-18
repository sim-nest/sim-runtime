// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The selected original is part of convergence, landing, and delivery.
//!
//! Delivery already refuses a replay that names another change. Convergence
//! and landing use the same rule. Case, counters, and a shared postimage do
//! not identify which committed original this submission is. An empty native
//! replay does not fulfill a required delivery, and a fixed recovery row
//! does not supply the missing observation.

use sim_kernel::{Datum, Symbol};

use super::CompletionGap;

pub(super) fn support_named_convergence(
    succession: &[&Datum],
    converge: &[&Datum],
    gaps: &mut Vec<CompletionGap>,
) {
    let Some(selected) = super::selected_change(succession) else {
        return;
    };
    let matched = super::pair(converge, "world/converge-v1")
        .is_some_and(|[first, second]| owns(first, &selected) && owns(second, &selected));
    if !matched {
        gaps.push(CompletionGap {
            claim: 7,
            reason: format!("converge-original:{selected}"),
        });
    }
}

pub(super) fn support_named_landing(
    succession: &[&Datum],
    land: &[&Datum],
    gaps: &mut Vec<CompletionGap>,
) {
    let Some(selected) = super::selected_change(succession) else {
        return;
    };
    let matched = super::pair(land, "world/land-checkout-v1")
        .is_some_and(|[first, second]| owns(first, &selected) && owns(second, &selected));
    if !matched {
        gaps.push(CompletionGap {
            claim: 3,
            reason: format!("land-original:{selected}"),
        });
    }
}

fn owns(fields: &[(Symbol, Datum)], selected: &str) -> bool {
    super::string_field(fields, "change").as_deref() == Some(selected)
}

/// An empty native replay does not fulfill the succession's required delivery.
///
/// Required work is the provider and the observed body named by both
/// succession selections. Credit needs a matching local observation and only
/// unrelated uncertain native-capability refusals. A required refusal, a
/// missing observation, or an unmatched observation stays open.
pub(super) fn support_required_delivery(
    succession: &[&Datum],
    deliver: &[&Datum],
    gaps: &mut Vec<CompletionGap>,
) {
    let Some([first, replay]) = super::pair(deliver, "world/deliver-v1") else {
        return;
    };
    let rows = match listed_fields(first) {
        Listed::Skip => return,
        Listed::Unreadable => {
            refuse(gaps, "unselected");
            return;
        }
        Listed::Rows(rows) => rows,
    };
    if !cached_noop(replay) {
        return;
    }
    let Some((selector, observed)) = required_selection(succession) else {
        refuse(gaps, "unselected");
        return;
    };
    let mut required = false;
    let mut diagnostic = true;
    for row in rows {
        let Some(fields) = node(row, "world/deliver-action-v1") else {
            diagnostic = false;
            continue;
        };
        if required_refusal(fields, &selector) {
            required = true;
        } else if !unrelated(fields, &selector) {
            diagnostic = false;
        }
    }
    if fulfilled(first, &selector, &observed) && !required && diagnostic {
        return;
    }
    refuse(gaps, &selector);
}

fn required_selection(succession: &[&Datum]) -> Option<(String, String)> {
    let [first, second] = super::pair(succession, "world/succession-v1")?;
    let left = work(&super::string_field(first, "selection")?)?;
    let right = work(&super::string_field(second, "selection")?)?;
    (left == right).then_some(left)
}

fn work(sentence: &str) -> Option<(String, String)> {
    let mut selector = None;
    let mut observed = None;
    let mut tokens = sentence.split_whitespace();
    while let Some(token) = tokens.next() {
        if token == "observed" {
            let body = tokens.next()?;
            if observed.is_some() || !segment(body) {
                return None;
            }
            observed = Some(body.to_owned());
            continue;
        }
        let Some(name) = token.strip_prefix("provider/") else {
            continue;
        };
        if selector.is_some() || name.contains('/') || !segment(name) {
            return None;
        }
        selector = Some(token.to_owned());
    }
    Some((selector?, observed?))
}

fn fulfilled(fields: &[(Symbol, Datum)], selector: &str, observed: &str) -> bool {
    let Field::One(destination) = field(fields, "destination") else {
        return false;
    };
    let Some(row) = node(destination, "world/deliver-observation-v1") else {
        return false;
    };
    super::string_field(row, "selector").as_deref() == Some(selector)
        && super::string_field(row, "observed").as_deref() == Some(observed)
        && bool_field(row, "matched") == Some(true)
        && number_field(row, "dispatches") == Some(0)
        && number_field(row, "effects") == Some(0)
}

fn cached_noop(fields: &[(Symbol, Datum)]) -> bool {
    super::string_field(fields, "realization").as_deref() == Some("native")
        && bool_field(fields, "noop") == Some(true)
        && number_field(fields, "effects") == Some(0)
        && matches!(listed_fields(fields), Listed::Skip)
}

fn unrelated(fields: &[(Symbol, Datum)], required: &str) -> bool {
    super::string_field(fields, "selector")
        .as_deref()
        .is_some_and(|selector| selector != required)
        && super::string_field(fields, "class").as_deref() == Some("uncertain")
        && super::string_field(fields, "provenance").as_deref() == Some("native-capability-missing")
        && number_field(fields, "dispatches") == Some(0)
}

fn required_refusal(fields: &[(Symbol, Datum)], required: &str) -> bool {
    super::string_field(fields, "selector").as_deref() == Some(required)
        && super::string_field(fields, "class").as_deref() == Some("uncertain")
}

enum Listed<'a> {
    Skip,
    Unreadable,
    Rows(&'a [Datum]),
}

fn listed_fields(fields: &[(Symbol, Datum)]) -> Listed<'_> {
    match field(fields, "actions") {
        Field::Absent => Listed::Skip,
        Field::Duplicate => Listed::Unreadable,
        Field::One(Datum::Vector(items)) if items.is_empty() => Listed::Skip,
        Field::One(Datum::Vector(items)) => Listed::Rows(items.as_slice()),
        Field::One(_) => Listed::Unreadable,
    }
}

fn node<'a>(value: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match value {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

enum Field<'a> {
    Absent,
    Duplicate,
    One(&'a Datum),
}

fn field<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Field<'a> {
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        if found.is_some() {
            return Field::Duplicate;
        }
        found = Some(value);
    }
    match found {
        Some(value) => Field::One(value),
        None => Field::Absent,
    }
}

fn number_field(fields: &[(Symbol, Datum)], name: &str) -> Option<u64> {
    match field(fields, name) {
        Field::One(Datum::Number(value)) => value.canonical.parse().ok(),
        _ => None,
    }
}

fn bool_field(fields: &[(Symbol, Datum)], name: &str) -> Option<bool> {
    match field(fields, name) {
        Field::One(Datum::Bool(value)) => Some(*value),
        _ => None,
    }
}

fn segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
}

fn refuse(gaps: &mut Vec<CompletionGap>, selector: &str) {
    gaps.push(CompletionGap {
        claim: 7,
        reason: format!("delivery-unfulfilled:{selector}"),
    });
}
