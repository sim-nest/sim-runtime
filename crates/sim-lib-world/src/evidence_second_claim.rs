// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 7 admission for the zero-work second pass.
//!
//! The two byte sequences are the second converge and deliver observation
//! and the compiled second-pass law. A mismatch is not stamped passing.
//! The subject is the occurrence. The submitted converge and deliver rows
//! are credited only when this occurrence's retained succession contains
//! each rendered row. The result is `completion/claim-7`. This module
//! does not admit claims 8 through 25 and does not read the stage
//! observation, the protected-use line, the package line, or the closure.

use std::collections::BTreeMap;

use sim_kernel::{Datum, Symbol};

use sim_conformance_evidence::{
    CheckScopeId, CheckedSubjectId, CheckerReceipt, CheckerReceiptId, EvidenceGrade, PolicyId,
    RevocationStatus,
};
use sim_lib_roadmap_runner::{
    DiscoveredDefinition, EvidenceClaim, ProofCatalog, ProofError, ProofLeaf,
    RetainedCheckerReceipt,
};

use crate::completion::{CheckerCatalog, ClaimAdmission};

const SCOPE: &str = "completion/claim-7";
const PROOF: &str = "claim-7-second-pass";
const RESULT: &str = "completion/claim-7";

/// Catalog, revocation, and the one claim-7 admission.
pub(crate) struct AdmittedSecond {
    /// Admitted claim 7 evidence.
    pub admission: ClaimAdmission,
    /// Catalog that admitted it, with that checker current.
    pub checks: CheckerCatalog,
}

/// Admits claim 7 when `retained` and `expected` are the same second-pass line.
///
/// # Errors
/// Returns an error when the bytes differ, the retained succession does
/// not contain each rendered row, the source deck is refused, or the
/// catalog will not reuse the receipt.
pub(crate) fn admit(occurrence: &str, bundle: &Datum) -> Result<AdmittedSecond, ProofError> {
    let Some((retained, expected)) = scope_lines(bundle) else {
        return Err(ProofError::Refused("second-pass"));
    };
    if retained.is_empty()
        || retained.as_bytes() != expected.as_bytes()
        || !second_in_succession(occurrence, bundle)
    {
        return Err(ProofError::Refused("second-pass"));
    }
    let storage = sha256_hex(expected.as_bytes());
    let source = source_deck(&storage);
    let row = pass_row(&source, &storage)?;
    let subject: CheckedSubjectId = super::super::sid(occurrence)?;
    let scope: CheckScopeId = super::super::sid(SCOPE)?;
    let policy: PolicyId = super::super::sid("policy/catalog")?;
    let leaf = ProofLeaf::ArtifactEquality {
        name: PROOF.into(),
        left: retained.as_bytes().to_vec(),
        right: expected.as_bytes().to_vec(),
    };
    let selected = [&row];
    let template = claim(
        &subject,
        &scope,
        &policy,
        &source,
        &row.semantic,
        &row.domain,
        super::super::sid("receipt/unused")?,
    );
    let bound = super::super::closure::input_closure(&leaf, &template, &selected)?;
    let binding = super::super::checker_binding_for(SCOPE)?;
    let invocation = binding
        .instantiate(
            super::super::sid("code/catalog")?,
            super::super::sid("pack/catalog")?,
            subject.clone(),
            scope.clone(),
            bound,
        )
        .map_err(|error| ProofError::Invalid(error.to_string()))?;
    let receipt = CheckerReceipt::passing(
        &invocation,
        super::super::sid(RESULT)?,
        EvidenceGrade::Release,
        super::super::sid("provenance/second-pass")?,
        policy.clone(),
        super::super::sid("support/checker")?,
        RevocationStatus::Current,
    )
    .map_err(|error| ProofError::Invalid(error.to_string()))?;
    let checker = receipt.id().clone();
    let mut catalog = ProofCatalog::new([leaf])?.with_checker_receipt(
        RetainedCheckerReceipt::new(binding, invocation, receipt),
        RevocationStatus::Current,
    )?;
    let admitted = catalog.admit_evidence(
        claim(
            &subject,
            &scope,
            &policy,
            &source,
            &row.semantic,
            &row.domain,
            checker.clone(),
        ),
        |_| RevocationStatus::Current,
    )?;
    let mut revocations = BTreeMap::new();
    revocations.insert(checker.clone(), RevocationStatus::Current);
    Ok(AdmittedSecond {
        admission: ClaimAdmission {
            claim: 7,
            admitted,
            checker,
        },
        checks: CheckerCatalog {
            catalog,
            scope,
            revocations,
            owners: BTreeMap::new(),
        },
    })
}

fn claim(
    subject: &CheckedSubjectId,
    scope: &CheckScopeId,
    policy: &PolicyId,
    source: &str,
    semantic: &str,
    domain: &str,
    checker: CheckerReceiptId,
) -> EvidenceClaim {
    EvidenceClaim {
        proof: PROOF.into(),
        subject: subject.clone(),
        scope: scope.clone(),
        checker_receipt: checker,
        projections: vec!["projection/second-pass".into()],
        environment: "environment/installed".into(),
        source_text: source.to_owned(),
        members: vec![semantic.to_owned()],
        domains: vec![domain.to_owned()],
        policies: vec![policy.clone()],
        supports: Vec::new(),
        telemetry: String::new(),
        requested_grade: Some(EvidenceGrade::Release),
    }
}

fn source_deck(storage: &str) -> String {
    format!(
        "sim-world-inputs-v1\ndomain pass/{name} . installed .\nmember pass/{name} registry {name} {version} . {storage} registry source\n",
        name = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// One second-pass row, using the catalog's length-prefixed identity.
fn pass_row(source: &str, storage: &str) -> Result<DiscoveredDefinition, ProofError> {
    let mut lines = source.lines().filter(|line| !line.trim().is_empty());
    if lines.next() != Some("sim-world-inputs-v1") {
        return Err(ProofError::Refused("missing-object"));
    }
    let domain = lines
        .next()
        .ok_or(ProofError::Refused("missing-object"))?
        .split_whitespace()
        .collect::<Vec<_>>();
    let member = lines
        .next()
        .ok_or(ProofError::Refused("missing-object"))?
        .split_whitespace()
        .collect::<Vec<_>>();
    if lines.next().is_some()
        || domain.len() != 5
        || domain[0] != "domain"
        || member.len() != 9
        || member[0] != "member"
        || member[1] != domain[1]
        || member[2] != "registry"
        || member[3] != env!("CARGO_PKG_NAME")
        || member[4] != env!("CARGO_PKG_VERSION")
        || member[6] != storage
        || member[7] != "registry"
    {
        return Err(ProofError::Refused("missing-object"));
    }
    let fields = [member[1], member[2], member[3], member[4], member[5]];
    Ok(DiscoveredDefinition {
        class: "package",
        domain: member[1].to_owned(),
        name: member[3].to_owned(),
        semantic: length_prefixed(std::iter::once("package").chain(fields)),
        storage: member[6].to_owned(),
    })
}

fn length_prefixed<'a>(fields: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    for field in fields {
        out.push_str(&field.len().to_string());
        out.push(':');
        out.push_str(field);
        out.push(';');
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn scope_lines(bundle: &Datum) -> Option<(String, String)> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let [first_converge, second_converge] = exact_pair(fields, "converge", "world/converge-v1")?;
    let [first_deliver, second_deliver] = exact_pair(fields, "deliver", "world/deliver-v1")?;
    let first_case = string_field(first_converge, "case")?;
    let first_invokes = number_field(first_converge, "invokes")?;
    if !first_case_law(&first_case) || first_invokes == 0 {
        return None;
    }
    let retained = observed_line(second_converge, first_deliver, second_deliver)?;
    let expected = law_line();
    Some((retained, expected))
}

fn first_case_law(case: &str) -> bool {
    matches!(
        case,
        "preserve" | "invalidate" | "oscillate" | "parallel" | "honest"
    )
}

fn law_line() -> String {
    "\
first-realization native
first-noop false
second-case native
second-invokes 0
second-effects 0
second-noop true
second-realization native
second-deliver-effects 0"
        .to_owned()
}

fn second_in_succession(occurrence: &str, bundle: &Datum) -> bool {
    let Some(log) = crate::stage_one::read_succession() else {
        return false;
    };
    if crate::succeed::occurrence_of(&log) != occurrence {
        return false;
    }
    let Some(fields) = node_fields(bundle, "world/linux-native-v1") else {
        return false;
    };
    rendered_vector(fields, "converge", "world/converge-v1", &log)
        && rendered_vector(fields, "deliver", "world/deliver-v1", &log)
}

fn rendered_vector(fields: &[(Symbol, Datum)], name: &str, tag: &str, log: &str) -> bool {
    let Some(Datum::Vector(rows)) = field(fields, name) else {
        return false;
    };
    !rows.is_empty()
        && rows.iter().all(|record| {
            if node_fields(record, tag).is_none() {
                return false;
            }
            let line = crate::command_steps::render(record);
            !line.is_empty() && log.lines().any(|row| row == line)
        })
}

fn observed_line(
    second_converge: &[(Symbol, Datum)],
    first_deliver: &[(Symbol, Datum)],
    second_deliver: &[(Symbol, Datum)],
) -> Option<String> {
    let first_realization = string_field(first_deliver, "realization")?;
    let first_noop = bool_field(first_deliver, "noop")?;
    let second_case = string_field(second_converge, "case")?;
    let second_invokes = number_field(second_converge, "invokes")?;
    let second_effects = number_field(second_converge, "effects")?;
    let second_noop = bool_field(second_deliver, "noop")?;
    let second_realization = string_field(second_deliver, "realization")?;
    let second_deliver_effects = number_field(second_deliver, "effects")?;
    if first_realization.is_empty() || second_case.is_empty() || second_realization.is_empty() {
        return None;
    }
    Some(format!(
        "first-realization {first_realization}\nfirst-noop {first_noop}\nsecond-case {second_case}\nsecond-invokes {second_invokes}\nsecond-effects {second_effects}\nsecond-noop {second_noop}\nsecond-realization {second_realization}\nsecond-deliver-effects {second_deliver_effects}",
        first_noop = flag_text(first_noop),
        second_noop = flag_text(second_noop),
    ))
}

fn flag_text(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn exact_pair<'a>(
    fields: &'a [(Symbol, Datum)],
    vector: &str,
    tag: &str,
) -> Option<[&'a [(Symbol, Datum)]; 2]> {
    let Datum::Vector(records) = field(fields, vector)? else {
        return None;
    };
    if records.len() != 2 {
        return None;
    }
    Some([
        node_fields(&records[0], tag)?,
        node_fields(&records[1], tag)?,
    ])
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

fn string_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name)? {
        Datum::String(value) => Some(value.clone()),
        _ => None,
    }
}

fn number_field(fields: &[(Symbol, Datum)], name: &str) -> Option<u64> {
    match field(fields, name)? {
        Datum::Number(value) => value.canonical.parse().ok(),
        _ => None,
    }
}

fn bool_field(fields: &[(Symbol, Datum)], name: &str) -> Option<bool> {
    match field(fields, name)? {
        Datum::Bool(value) => Some(*value),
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
