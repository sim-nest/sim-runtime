// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Linux native records the completion owner reads.
//!
//! A portable fresh record with Linux absent is not this subject. The
//! bundle is built from the guest succession log. Qualification reads
//! those records, including a failed attempt in that pass. It does not
//! trust a counter the fresh command printed on its own. Support 6 reads
//! the owner stage observation. A log line or a constructed proof does not
//! supply that observation.

use sim_kernel::{Datum, Symbol};

use super::CompletionGap;
use super::native_cleanup::NativeCleanup;

#[path = "linux_original.rs"]
pub(crate) mod linux_original;

#[path = "linux_stage.rs"]
mod linux_stage;

pub use linux_stage::{ColdStageObservation, NativeStageProof, StageOneObservation};

const POLICY: &str = "policy/no-v3-disclosure";

/// Parses `#(world/...)` records from a succession log into one bundle.
///
/// One `WORLD_VERSION` header is kept. A second header is refused, so
/// rows from an earlier transcript cannot join a later one. A record
/// before that header is refused. A header line without a space is
/// refused. A line that starts a record and does not parse is refused.
/// Prose lines are ignored. A failed fresh, converge, deliver, recover,
/// checkout, or succession attempt stays in that pass.
/// The bundle is not a seal.
///
/// # Errors
///
/// Returns one gap when a record line does not parse, when a header is
/// missing or malformed, or when a second world version header appears.
pub fn native_bundle_from_log(log: &str) -> Result<Datum, Vec<CompletionGap>> {
    let mut fresh = Vec::new();
    let mut journal = Vec::new();
    let mut land = Vec::new();
    let mut converge = Vec::new();
    let mut deliver = Vec::new();
    let mut protected = Vec::new();
    let mut recover = Vec::new();
    let mut replay = Vec::new();
    let specimen = Vec::new();
    let mut succession = Vec::new();
    let mut stage_rows = Vec::new();
    let mut cold_rows = Vec::new();
    let mut world_version = String::new();
    let mut saw_version = false;
    let mut saw_record = false;
    for line in log.lines() {
        let line = line.trim();
        if is_malformed_version(line) {
            return Err(vec![gap(2, "support-2")]);
        }
        if let Some(version) = line.strip_prefix("WORLD_VERSION ") {
            let version = version.trim();
            if version.is_empty() || saw_version || saw_record {
                return Err(vec![gap(2, "support-2")]);
            }
            saw_version = true;
            world_version = version.to_owned();
            continue;
        }
        if !line.starts_with("#(") {
            continue;
        }
        if !saw_version {
            return Err(vec![gap(2, "support-2")]);
        }
        saw_record = true;
        let Some(record) = crate::deliver::parse_datum(line) else {
            return Err(vec![gap(18, "linux-record-unreadable")]);
        };
        let tag = record_tag(&record);
        match tag.as_str() {
            "world/fresh-v1" | "world/fresh-gap-v1" => fresh.push(record),
            "world/journal-export-v1" => journal.push(record),
            "world/land-checkout-v1" => land.push(record),
            "world/land-checkout-gap-v1" => {
                if !provisioned(&record) {
                    land.push(record);
                }
            }
            "world/converge-v1" | "world/converge-gap-v1" => converge.push(record),
            "world/deliver-v1" | "world/deliver-gap-v1" => deliver.push(record),
            "world/protected-use-v1" => protected.push(record),
            "world/recover-v1" | "world/recover-gap-v1" => recover.push(record),
            "world/journal-replay-v1" => replay.push(record),
            "world/succession-v1" | "world/succession-gap-v1" => succession.push(record),
            "world/stage-one-v1" => stage_rows.push(record),
            "world/cold-stage-v1" => cold_rows.push(record),
            _ => {}
        }
    }
    if !saw_version {
        return Err(vec![gap(2, "support-2")]);
    }
    Ok(node(
        "linux-native-v1",
        vec![
            ("cold-stage", Datum::Vector(cold_rows)),
            ("converge", Datum::Vector(converge)),
            ("deliver", Datum::Vector(deliver)),
            ("fresh", Datum::Vector(fresh)),
            ("journal", Datum::Vector(journal)),
            ("land", Datum::Vector(land)),
            ("protected", Datum::Vector(protected)),
            ("recover", Datum::Vector(recover)),
            ("replay", Datum::Vector(replay)),
            ("specimen", Datum::Vector(specimen)),
            ("stage-one", Datum::Vector(stage_rows)),
            ("succession", Datum::Vector(succession)),
            ("world-version", Datum::String(world_version)),
        ],
    ))
}

pub(super) fn qualify(
    record: &Datum,
    occurrence: &str,
    stages: Option<&NativeStageProof>,
    cleanup: Option<&NativeCleanup>,
    gaps: &mut Vec<CompletionGap>,
) {
    let Some(fields) = node_fields(record, "world/linux-native-v1") else {
        gaps.push(gap(18, "linux-record-unreadable"));
        return;
    };
    let fresh = nodes(fields, "fresh");
    let land = nodes(fields, "land");
    let converge = nodes(fields, "converge");
    let deliver = nodes(fields, "deliver");
    let recover = nodes(fields, "recover");
    let specimen = nodes(fields, "specimen");
    let succession = nodes(fields, "succession");
    let specimen_fields = fields
        .iter()
        .filter(|(symbol, _)| symbol.as_qualified_str() == "specimen")
        .count();
    if specimen_fields != 1
        || fields.iter().any(|(symbol, value)| {
            symbol.as_qualified_str() == "specimen" && !matches!(value, Datum::Vector(_))
        })
    {
        gaps.push(gap(23, "construction-specimen"));
    }
    let version = string_field(fields, "world-version").unwrap_or_default();
    support_disclosure(&deliver, &succession, gaps);
    support_identity(&land, &succession, &version, gaps);
    support_land(&land, gaps);
    support_journal(&land, gaps);
    support_linux(&fresh, &succession, gaps);
    support_specimen(&fresh, &specimen, &succession, gaps);
    support_second_pass(&converge, &deliver, gaps);
    linux_original::support_named_convergence(&succession, &converge, gaps);
    linux_original::support_named_landing(&succession, &land, gaps);
    support_named_delivery(&succession, &deliver, gaps);
    linux_original::support_required_delivery(&succession, &deliver, gaps);
    support_succession_quiet(&succession, gaps);
    support_recover(&recover, gaps);
    let cleanup = cleanup.filter(|trace| trace.bound_to(occurrence));
    support_effects(
        &fresh,
        &converge,
        &deliver,
        &recover,
        &succession,
        cleanup,
        gaps,
    );
    support_release(&fresh, &succession, &version, gaps);
    linux_stage::support(stages, occurrence, gaps);
}

pub(super) fn bind_state(
    state: &super::RebuiltExecution,
    record: &Datum,
    gaps: &mut Vec<CompletionGap>,
) {
    let Some(fields) = node_fields(record, "world/linux-native-v1") else {
        return;
    };
    let Some(postimage) = nodes(fields, "land")
        .first()
        .and_then(|land| row(land, "world/land-checkout-v1"))
        .and_then(|fields| string_field(fields, "postimage-sha256"))
    else {
        return;
    };
    if !state
        .artifacts
        .iter()
        .any(|artifact| artifact.postimage == postimage)
    {
        gaps.push(gap(12, "support-3"));
    }
}

fn support_disclosure(deliver: &[&Datum], succession: &[&Datum], gaps: &mut Vec<CompletionGap>) {
    let origin = succession.iter().all(|record| {
        row(record, "world/succession-v1")
            .and_then(|fields| string_field(fields, "origin"))
            .as_deref()
            == Some("registry")
    });
    let disclosure = !deliver.is_empty()
        && deliver.iter().all(|record| {
            row(record, "world/deliver-v1")
                .and_then(|fields| string_field(fields, "disclosure"))
                .as_deref()
                == Some(POLICY)
        });
    if !origin || !disclosure || succession.is_empty() {
        gaps.push(gap(1, "support-1"));
    }
}

fn support_identity(
    land: &[&Datum],
    succession: &[&Datum],
    version: &str,
    gaps: &mut Vec<CompletionGap>,
) {
    let hashes_ok = land.iter().all(|record| {
        let Some(fields) = row(record, "world/land-checkout-v1") else {
            return false;
        };
        let postimage = string_field(fields, "postimage-sha256").unwrap_or_default();
        let head = string_field(fields, "head").unwrap_or_default();
        is_hex(&postimage, 64) && !head.is_empty() && postimage != head
    });
    let mut change_ids = Vec::new();
    let rows_ok = succession.iter().all(|record| {
        let Some(fields) = row(record, "world/succession-v1") else {
            return false;
        };
        let change = string_field(fields, "change").unwrap_or_default();
        let change_id = string_field(fields, "change-id").unwrap_or_default();
        let distinct = is_hex(&change_id, 64) && change_id != change;
        change_ids.push(change_id);
        distinct
    });
    let change_ok =
        rows_ok && !change_ids.is_empty() && change_ids.windows(2).all(|pair| pair[0] == pair[1]);
    if !version_token(version) || !hashes_ok || !change_ok || land.is_empty() {
        gaps.push(gap(2, "support-2"));
    }
}

fn repeated_name(record: &Datum, name: &str) -> bool {
    match record {
        Datum::Node { fields, .. } => {
            fields
                .iter()
                .filter(|(symbol, _)| symbol.as_qualified_str() == name)
                .count()
                > 1
        }
        _ => false,
    }
}

fn is_malformed_version(line: &str) -> bool {
    line.starts_with("WORLD_VERSION") && !line.starts_with("WORLD_VERSION ")
}

fn version_token(version: &str) -> bool {
    let bytes = version.as_bytes();
    bytes.first() != Some(&b'.')
        && bytes.last() != Some(&b'.')
        && bytes.iter().any(u8::is_ascii_digit)
        && !version.contains("..")
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_digit() || *byte == b'.')
}

fn support_land(land: &[&Datum], gaps: &mut Vec<CompletionGap>) {
    let Some([first, second]) = pair(land, "world/land-checkout-v1") else {
        gaps.push(gap(3, "support-3"));
        return;
    };
    let same = string_field(first, "postimage-sha256") == string_field(second, "postimage-sha256");
    if number_field(first, "writes") != Some(1)
        || number_field(second, "writes") != Some(0)
        || !same
        || string_field(second, "reason").as_deref() != Some("already-landed")
    {
        gaps.push(gap(3, "support-3"));
    }
}

fn support_journal(land: &[&Datum], gaps: &mut Vec<CompletionGap>) {
    let Some([first, second]) = pair(land, "world/land-checkout-v1") else {
        gaps.push(gap(4, "support-4"));
        return;
    };
    let head = string_field(first, "head").unwrap_or_default();
    if head.is_empty() || string_field(second, "head").as_deref() != Some(head.as_str()) {
        gaps.push(gap(4, "support-4"));
    }
}

fn support_linux(fresh: &[&Datum], succession: &[&Datum], gaps: &mut Vec<CompletionGap>) {
    let fresh_rows = fresh
        .iter()
        .filter_map(|record| row(record, "world/fresh-v1"))
        .collect::<Vec<_>>();
    let succession_rows = succession
        .iter()
        .filter_map(|record| row(record, "world/succession-v1"))
        .collect::<Vec<_>>();
    if fresh_rows.len() != 2 || succession_rows.is_empty() {
        gaps.push(gap(18, "support-5"));
        return;
    }
    let linux_absent = fresh_rows
        .iter()
        .chain(succession_rows.iter())
        .any(|fields| string_field(fields, "linux").as_deref() == Some("absent"));
    if linux_absent {
        gaps.push(gap(18, "linux-absent"));
        return;
    }
    let native = fresh_rows.iter().all(|fields| {
        string_field(fields, "linux").as_deref() == Some("native")
            && string_field(fields, "succession").as_deref() == Some("native")
            && string_field(fields, "seal").as_deref() == Some("unclaimed")
            && bool_field(fields, "resident") == Some(true)
            && !string_field(fields, "project")
                .unwrap_or_default()
                .trim()
                .is_empty()
            && !string_field(fields, "change")
                .unwrap_or_default()
                .trim()
                .is_empty()
    }) && succession_rows
        .iter()
        .all(|fields| string_field(fields, "linux").as_deref() == Some("native"));
    if !native {
        gaps.push(gap(18, "support-5"));
    }
}

fn support_specimen(
    fresh: &[&Datum],
    specimen: &[&Datum],
    succession: &[&Datum],
    gaps: &mut Vec<CompletionGap>,
) {
    if specimen.iter().any(|record| {
        repeated_name(record, "reason") || repeated_name(record, "change") || !known_record(record)
    }) {
        gaps.push(gap(23, "construction-specimen"));
    }
    let construction = specimen.iter().chain(fresh.iter()).any(|record| {
        row(record, "world/fresh-gap-v1")
            .and_then(|fields| string_field(fields, "reason"))
            .as_deref()
            == Some("construction-specimen")
    }) || specimen
        .iter()
        .chain(fresh.iter())
        .any(|record| shade_change(record, "world/fresh-v1"))
        || specimen
            .iter()
            .chain(succession.iter())
            .any(|record| shade_change(record, "world/succession-v1"));
    if construction {
        gaps.push(gap(23, "construction-specimen"));
    }
}

fn known_record(record: &Datum) -> bool {
    matches!(
        record_tag(record).as_str(),
        "world/fresh-v1"
            | "world/fresh-gap-v1"
            | "world/land-checkout-v1"
            | "world/land-checkout-gap-v1"
            | "world/converge-v1"
            | "world/converge-gap-v1"
            | "world/deliver-v1"
            | "world/deliver-gap-v1"
            | "world/recover-v1"
            | "world/recover-gap-v1"
            | "world/succession-v1"
            | "world/succession-gap-v1"
    )
}

fn shade_change(record: &Datum, tag: &str) -> bool {
    row(record, tag)
        .and_then(|fields| string_field(fields, "change"))
        .as_deref()
        == Some("shade-1")
}

pub(super) fn support_named_delivery(
    succession: &[&Datum],
    deliver: &[&Datum],
    gaps: &mut Vec<CompletionGap>,
) {
    let Some(selected) = selected_change(succession) else {
        return;
    };
    let matched = pair(deliver, "world/deliver-v1").is_some_and(|[_, replay]| {
        string_field(replay, "change").as_deref() == Some(selected.as_str())
            && string_field(replay, "publication").as_deref()
                == Some(format!("deliver/native/{selected}").as_str())
    });
    if !matched {
        gaps.push(CompletionGap {
            claim: 4,
            reason: format!("delivery-replay:{selected}"),
        });
    }
}

pub(super) fn selected_change(succession: &[&Datum]) -> Option<String> {
    let mut selected = None;
    for record in succession {
        let fields = row(record, "world/succession-v1")?;
        let id = string_field(fields, "change-id")?;
        if !is_hex(&id, 64) {
            return None;
        }
        if selected.as_ref().is_some_and(|found| found != &id) {
            return None;
        }
        selected = Some(id);
    }
    selected
}

fn support_second_pass(converge: &[&Datum], deliver: &[&Datum], gaps: &mut Vec<CompletionGap>) {
    let (Some([first_converge, second_converge]), Some([first_deliver, second_deliver])) = (
        pair(converge, "world/converge-v1"),
        pair(deliver, "world/deliver-v1"),
    ) else {
        gaps.push(gap(12, "second-pass-work"));
        return;
    };
    let first_case = string_field(first_converge, "case");
    let first_invokes = number_field(first_converge, "invokes");
    if string_field(second_converge, "case").as_deref() == Some("preserve")
        || string_field(second_deliver, "realization").as_deref() == Some("model")
        || first_case.as_deref() == Some("native")
        || string_field(first_deliver, "realization").as_deref() != Some("native")
        || bool_field(first_deliver, "noop") != Some(false)
    {
        gaps.push(gap(12, "model-seal"));
    }
    if first_invokes.is_none_or(|value| value == 0)
        || !converge_law(first_case.as_deref())
        || number_field(second_converge, "invokes") != Some(0)
        || number_field(second_converge, "effects") != Some(0)
        || bool_field(second_deliver, "noop") != Some(true)
        || number_field(second_deliver, "effects") != Some(0)
        || string_field(second_deliver, "realization").as_deref() != Some("native")
        || string_field(second_converge, "case").as_deref() != Some("native")
    {
        gaps.push(gap(12, "second-pass-work"));
    }
}

fn support_succession_quiet(succession: &[&Datum], gaps: &mut Vec<CompletionGap>) {
    let quiet = succession.iter().all(|record| {
        let Some(fields) = row(record, "world/succession-v1") else {
            return false;
        };
        number_field(fields, "converge-second") == Some(0)
            && number_field(fields, "deliver-second") == Some(0)
            && number_field(fields, "holds") == Some(0)
            && string_field(fields, "recovery").as_deref() == Some("match")
    });
    if succession.is_empty() || !quiet {
        gaps.push(gap(12, "second-pass-work"));
    }
}

fn support_recover(recover: &[&Datum], gaps: &mut Vec<CompletionGap>) {
    let Some([first, second]) = pair(recover, "world/recover-v1") else {
        gaps.push(gap(15, "repeated-action"));
        return;
    };
    let first_case = string_field(first, "case");
    let first_invokes = number_field(first, "invokes");
    if first_case.as_deref() == Some("native")
        || string_field(second, "case").as_deref() != Some("native")
        || first_invokes.is_none_or(|value| value == 0)
        || !recover_law(first_case.as_deref())
        || number_field(first, "effects") != Some(0)
        || number_field(second, "invokes") != Some(0)
        || number_field(second, "effects") != Some(0)
    {
        gaps.push(gap(15, "repeated-action"));
    }
}

fn support_effects(
    fresh: &[&Datum],
    converge: &[&Datum],
    deliver: &[&Datum],
    recover: &[&Datum],
    succession: &[&Datum],
    cleanup: Option<&NativeCleanup>,
    gaps: &mut Vec<CompletionGap>,
) {
    let records = fresh.len() + converge.len() + deliver.len() + recover.len() + succession.len();
    let quiet = effects_quiet(fresh, converge, deliver, recover, succession);
    let cleanup_holds = cleanup.is_some_and(NativeCleanup::holds);
    if records == 0 || !quiet || !cleanup_holds {
        gaps.push(gap(20, "support-9"));
    }
}

fn effects_quiet(
    fresh: &[&Datum],
    converge: &[&Datum],
    deliver: &[&Datum],
    recover: &[&Datum],
    succession: &[&Datum],
) -> bool {
    fresh
        .iter()
        .chain(converge)
        .chain(deliver)
        .chain(recover)
        .chain(succession)
        .all(|record| {
            let Some(fields) = record_fields(record) else {
                return false;
            };
            number_field(fields, "effects") == Some(0)
                && number_field(fields, "subprocesses") == Some(0)
                && bool_field(fields, "resident") == Some(true)
        })
}

fn support_release(
    fresh: &[&Datum],
    succession: &[&Datum],
    version: &str,
    gaps: &mut Vec<CompletionGap>,
) {
    let Some([first, second]) = pair(fresh, "world/fresh-v1") else {
        gaps.push(gap(21, "support-10"));
        return;
    };
    let Some([first_succession, second_succession]) = pair(succession, "world/succession-v1")
    else {
        gaps.push(gap(21, "support-10"));
        return;
    };
    let change = string_field(first, "change").unwrap_or_default();
    let closed_linux = [first_succession, second_succession]
        .iter()
        .all(|fields| string_field(fields, "closed").as_deref() == Some("linux"));
    let bound = !change.is_empty()
        && string_field(second, "change").as_deref() == Some(change.as_str())
        && string_field(first_succession, "change").as_deref() == Some(change.as_str())
        && string_field(second_succession, "change").as_deref() == Some(change.as_str())
        && string_field(first, "project") == string_field(second, "project");
    if !closed_linux || !bound || version.is_empty() {
        gaps.push(gap(21, "support-10"));
    }
}

pub(super) fn pair<'a>(records: &[&'a Datum], tag: &str) -> Option<[&'a [(Symbol, Datum)]; 2]> {
    if records.len() != 2 {
        return None;
    }
    Some([row(records[0], tag)?, row(records[1], tag)?])
}

fn row<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    node_fields(record, tag)
}

fn record_fields(record: &Datum) -> Option<&[(Symbol, Datum)]> {
    match record {
        Datum::Node { fields, .. } => Some(fields),
        _ => None,
    }
}

/// Custody creates the checkout before the pair. That acknowledgement is
/// not a landing. Every other checkout gap still breaks the pair.
fn provisioned(record: &Datum) -> bool {
    record_fields(record)
        .and_then(|fields| string_field(fields, "reason"))
        .as_deref()
        == Some("provisioned")
}

fn record_tag(record: &Datum) -> String {
    match record {
        Datum::Node { tag, .. } => tag.as_qualified_str(),
        _ => String::new(),
    }
}

fn nodes<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Vec<&'a Datum> {
    match field(fields, name) {
        Some(Datum::Vector(items)) => items.iter().collect(),
        _ => Vec::new(),
    }
}

fn converge_law(case: Option<&str>) -> bool {
    matches!(
        case,
        Some("preserve" | "invalidate" | "oscillate" | "parallel" | "honest")
    )
}

fn recover_law(case: Option<&str>) -> bool {
    matches!(case, Some("stop" | "admit" | "descent" | "image" | "plan"))
}

fn is_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn node(name: &str, fields: Vec<(&str, Datum)>) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", name),
        fields: fields
            .into_iter()
            .map(|(name, value)| (Symbol::new(name), value))
            .collect(),
    }
}

fn gap(claim: u8, reason: &str) -> CompletionGap {
    CompletionGap {
        claim,
        reason: reason.to_owned(),
    }
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

pub(super) fn string_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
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

fn bool_field(fields: &[(Symbol, Datum)], name: &str) -> Option<bool> {
    match field(fields, name) {
        Some(Datum::Bool(value)) => Some(*value),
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
