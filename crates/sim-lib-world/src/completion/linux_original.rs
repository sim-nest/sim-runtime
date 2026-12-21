// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The selected original is part of convergence, landing, and delivery.
//!
//! Delivery already refuses a replay that names another change. Convergence
//! and landing use the same rule. Case, counters, and a shared postimage do
//! not identify which committed original this submission is. The change id
//! identifies that original, and the first convergence record is the preserve
//! law. When the
//! succession file is absent, a landing names the change bound to the
//! foreign postimage. A present log with no succession row refuses a named
//! id before the write, and the omitted id keeps that checkout. A succession
//! that names a project admits that change only when its selector and
//! observed edit authorize the postimage. A succession that names one base
//! head admits that landing only when the checkout head and both landing
//! records name it. A succession that names no project
//! does not claim an edit, so the change id remains the original. The named
//! checkout still refuses before writing unless the live succession
//! authorizes the postimage. Omitting the change id still refuses an
//! unreadable succession and a selected succession that does not authorize
//! the postimage. A disputed log keeps the omitted checkout. An empty native replay
//! does not fulfill a required delivery, and a fixed recovery row does not
//! supply the missing observation.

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
    let matched = super::pair(converge, "world/converge-v1").is_some_and(|[first, second]| {
        owns(first, &selected)
            && owns(second, &selected)
            && super::string_field(first, "case").as_deref() == Some("preserve")
    });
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
    let authorized = edit_authorization(succession);
    let base = base_head_of_rows(succession);
    let matched = super::pair(land, "world/land-checkout-v1").is_some_and(|[first, second]| {
        owns(first, &selected)
            && owns(second, &selected)
            && postimage_authorized(&authorized, first, second)
            && base_head_matches(&base, first, second)
    });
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

/// The edit decision and the base head from one succession read.
pub(crate) enum CheckoutIntent {
    /// Return this reason before observation.
    Stop(&'static str),
    /// Admit the edit.
    Carry(Carried),
}

/// Head captured with the edit, and the bytes a named selection authorizes.
pub(crate) struct Carried {
    /// `Some` is the head the checkout must show.
    pub(crate) head: Option<String>,
    /// `Some` replaces the candidate postimage. `None` keeps the candidate.
    pub(crate) postimage: Option<Vec<u8>>,
}

fn open_carry() -> CheckoutIntent {
    CheckoutIntent::Carry(Carried {
        head: None,
        postimage: None,
    })
}

/// Reads the succession once and binds the edit to that base head.
///
/// Absence still admits [`crate::land::bound_change`] when the caller names
/// that id, and carries no head. A present log with no succession row, or a
/// disputed log, keeps the omitted checkout and refuses a named id. A
/// selected log admits the edit only when its project, selector, and
/// observed edit authorize a performed postimage. A named caller carries
/// those bytes. An omitted caller carries them only when they are the
/// candidate postimage. The carry then holds the base head named by that
/// same log. A disputed base head stops. A log that names no base head
/// carries none.
pub(crate) fn admit_intent(postimage: &[u8], change: Option<&str>) -> CheckoutIntent {
    use crate::stage_one::{SuccessionRead, read_succession_state};
    match read_succession_state() {
        SuccessionRead::Unreadable => CheckoutIntent::Stop("unreadable-succession"),
        SuccessionRead::Absent => match named_bound(postimage, change) {
            Some(reason) => CheckoutIntent::Stop(reason),
            None => open_carry(),
        },
        SuccessionRead::Present(log) => intent_of_log(&log, postimage, change),
    }
}

fn intent_of_log(log: &str, postimage: &[u8], change: Option<&str>) -> CheckoutIntent {
    let Ok(bundle) = super::native_bundle_from_log(log) else {
        return named_stop(change);
    };
    let Ok(rows) = succession_rows(&bundle) else {
        return named_stop(change);
    };
    match change_of_rows(&rows) {
        LandingChange::Disputed | LandingChange::Unselected if change.is_none() => open_carry(),
        LandingChange::Disputed | LandingChange::Unselected => {
            CheckoutIntent::Stop("unrelated-change")
        }
        LandingChange::Selected(found) if change.is_some_and(|id| id != found) => {
            CheckoutIntent::Stop("unrelated-change")
        }
        LandingChange::Selected(_) => match edit_authorization(&rows) {
            EditAuthorization::Bytes(bytes)
                if change.is_some() || bytes.as_slice() == postimage =>
            {
                carried_head(&rows, bytes)
            }
            _ => CheckoutIntent::Stop("unauthorized-edit"),
        },
    }
}

fn named_stop(change: Option<&str>) -> CheckoutIntent {
    if change.is_none() {
        open_carry()
    } else {
        CheckoutIntent::Stop("unrelated-change")
    }
}

fn carried_head(rows: &[&Datum], postimage: Vec<u8>) -> CheckoutIntent {
    let head = match base_head_of_rows(rows) {
        BaseHead::Absent => None,
        BaseHead::One(head) => Some(head),
        BaseHead::Disputed => return CheckoutIntent::Stop("foreign-head"),
    };
    CheckoutIntent::Carry(Carried {
        head,
        postimage: Some(postimage),
    })
}

enum BaseHead {
    Absent,
    One(String),
    Disputed,
}

fn base_head_of_rows(rows: &[&Datum]) -> BaseHead {
    let mut found = None;
    let mut named = 0usize;
    let mut succession = 0usize;
    for record in rows {
        let Datum::Node { tag, fields } = record else {
            continue;
        };
        if tag.as_qualified_str() != "world/succession-v1" {
            continue;
        }
        succession += 1;
        match super::string_field(fields, "base-head") {
            Some(head) if object_head(&head) => {
                if found.as_ref().is_some_and(|have| have != &head) {
                    return BaseHead::Disputed;
                }
                found = Some(head);
                named += 1;
            }
            Some(_) => return BaseHead::Disputed,
            None => {}
        }
    }
    if named == 0 {
        return BaseHead::Absent;
    }
    if named != succession {
        return BaseHead::Disputed;
    }
    match found {
        Some(head) => BaseHead::One(head),
        None => BaseHead::Absent,
    }
}

fn base_head_matches(
    base: &BaseHead,
    first: &[(Symbol, Datum)],
    second: &[(Symbol, Datum)],
) -> bool {
    let BaseHead::One(expected) = base else {
        return matches!(base, BaseHead::Absent);
    };
    super::string_field(first, "head").as_deref() == Some(expected.as_str())
        && super::string_field(second, "head").as_deref() == Some(expected.as_str())
}

fn object_head(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn named_bound(postimage: &[u8], change: Option<&str>) -> Option<&'static str> {
    change.and_then(|id| bound_or_unrelated(postimage, id))
}

fn bound_or_unrelated(postimage: &[u8], id: &str) -> Option<&'static str> {
    if crate::land::bound_change(postimage) == id {
        None
    } else {
        Some("unrelated-change")
    }
}

enum EditAuthorization {
    Unclaimed,
    Refused,
    Bytes(Vec<u8>),
}

fn edit_authorization(succession: &[&Datum]) -> EditAuthorization {
    let mut saw_bare = false;
    let mut project = None;
    let mut selector = None;
    let mut edit = None;
    for record in succession {
        let Datum::Node { tag, fields } = record else {
            return EditAuthorization::Refused;
        };
        if tag.as_qualified_str() != "world/succession-v1" {
            return EditAuthorization::Refused;
        }
        let Some(found_project) = super::string_field(fields, "project") else {
            if project.is_some() {
                return EditAuthorization::Refused;
            }
            saw_bare = true;
            continue;
        };
        if saw_bare {
            return EditAuthorization::Refused;
        }
        let Some(sentence) = super::string_field(fields, "selection") else {
            return EditAuthorization::Refused;
        };
        let Some((found_selector, found_edit)) = observed_edit(&sentence, &found_project) else {
            return EditAuthorization::Refused;
        };
        if project.as_ref().is_some_and(|have| have != &found_project)
            || selector
                .as_ref()
                .is_some_and(|have| have != &found_selector)
            || edit.as_ref().is_some_and(|have| have != &found_edit)
        {
            return EditAuthorization::Refused;
        }
        project = Some(found_project);
        selector = Some(found_selector);
        edit = Some(found_edit);
    }
    let (Some(project), Some(selector), Some(edit)) = (project, selector, edit) else {
        return EditAuthorization::Unclaimed;
    };
    match crate::land::authorized_postimage(&project, &selector, &edit) {
        Some(bytes) => EditAuthorization::Bytes(bytes),
        None => EditAuthorization::Refused,
    }
}

fn postimage_authorized(
    authorized: &EditAuthorization,
    first: &[(Symbol, Datum)],
    second: &[(Symbol, Datum)],
) -> bool {
    let EditAuthorization::Bytes(bytes) = authorized else {
        return matches!(authorized, EditAuthorization::Unclaimed);
    };
    let digest = crate::land::postimage_digest(bytes);
    super::string_field(first, "postimage-sha256").as_deref() == Some(digest.as_str())
        && super::string_field(second, "postimage-sha256").as_deref() == Some(digest.as_str())
}

fn observed_edit(sentence: &str, project: &str) -> Option<(String, String)> {
    let mut tokens = sentence.split_whitespace();
    let _id = tokens.next()?;
    let named = tokens.next()?;
    let selector = tokens.next()?;
    let status = tokens.next()?;
    let value = tokens.next()?;
    if tokens.next().is_some() || status != "observed" || named != project || !port_rest(selector) {
        return None;
    }
    Some((selector.to_owned(), value.to_owned()))
}

fn port_rest(selector: &str) -> bool {
    let Some((port, rest)) = selector.split_once('/') else {
        return false;
    };
    token_part(port) && token_part(rest) && !rest.contains('/')
}

fn token_part(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('-')
        && !value.starts_with('.')
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '.' || ch == '_')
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

/// How a succession log names the change a landing may record.
#[derive(Debug)]
pub(crate) enum LandingChange {
    /// The log names no succession row.
    Unselected,
    /// Every succession row names this id.
    Selected(String),
    /// The rows do not name one 64-digit id.
    Disputed,
}

/// The change id named by `log`, using the succession bundle's own rows.
#[cfg(test)]
pub(crate) fn landing_change(log: &str) -> LandingChange {
    let Ok(bundle) = super::native_bundle_from_log(log) else {
        return LandingChange::Disputed;
    };
    let Ok(rows) = succession_rows(&bundle) else {
        return LandingChange::Disputed;
    };
    change_of_rows(&rows)
}

fn change_of_rows(rows: &[&Datum]) -> LandingChange {
    if rows.is_empty() {
        return LandingChange::Unselected;
    }
    let mut selected = None;
    for record in rows {
        let Datum::Node { tag, fields } = record else {
            return LandingChange::Disputed;
        };
        if tag.as_qualified_str() != "world/succession-v1" {
            return LandingChange::Disputed;
        }
        let Some(id) = super::string_field(fields, "change-id") else {
            return LandingChange::Disputed;
        };
        if !hex_id(&id) || selected.as_ref().is_some_and(|found| found != &id) {
            return LandingChange::Disputed;
        }
        selected = Some(id);
    }
    match selected {
        Some(id) => LandingChange::Selected(id),
        None => LandingChange::Disputed,
    }
}

/// `land-original` when the landing rows do not name the succession change,
/// or when a project-bearing succession does not authorize their postimage.
#[cfg(test)]
pub(crate) fn landing_original_gap(succession: &[&Datum], land: &[&Datum]) -> Option<String> {
    let mut gaps = Vec::new();
    support_named_landing(succession, land, &mut gaps);
    gaps.into_iter()
        .find(|gap| gap.reason.starts_with("land-original:"))
        .map(|gap| gap.reason)
}

fn succession_rows(bundle: &Datum) -> Result<Vec<&Datum>, ()> {
    let Datum::Node { tag, fields } = bundle else {
        return Err(());
    };
    if tag.as_qualified_str() != "world/linux-native-v1" {
        return Err(());
    }
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != "succession" {
            continue;
        }
        if found.is_some() {
            return Err(());
        }
        found = Some(value);
    }
    match found {
        Some(Datum::Vector(items)) => Ok(items.iter().collect()),
        _ => Err(()),
    }
}

fn hex_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}
