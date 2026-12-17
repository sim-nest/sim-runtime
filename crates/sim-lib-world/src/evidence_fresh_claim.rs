// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 10 admission for the fresh pair.
//!
//! The two byte sequences are the fresh observation and the compiled
//! fresh law for the succession change and project. A mismatch is not
//! stamped passing. The subject is the occurrence. The result is
//! `completion/claim-10`. This module does not admit claims 11 through
//! 25 and does not read the recovery line, the second-pass line, the
//! stage observation, a stage log line, the protected-use line, the
//! delivery line, the land pair, the closure, or the package line.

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

const SCOPE: &str = "completion/claim-10";
const PROOF: &str = "claim-10-fresh";
const RESULT: &str = "completion/claim-10";

/// Catalog, revocation, and the one claim-10 admission.
pub(crate) struct AdmittedFresh {
    /// Admitted claim 10 evidence.
    pub admission: ClaimAdmission,
    /// Catalog that admitted it, with that checker current.
    pub checks: CheckerCatalog,
}

/// Admits claim 10 when `retained` and `expected` are the same fresh line.
///
/// # Errors
/// Returns an error when the bytes differ, the source deck is refused, or
/// the catalog will not reuse the receipt.
pub(crate) fn admit(occurrence: &str, bundle: &Datum) -> Result<AdmittedFresh, ProofError> {
    let Some((retained, expected)) = scope_lines(bundle) else {
        return Err(ProofError::Refused("fresh"));
    };
    if retained.is_empty() || retained.as_bytes() != expected.as_bytes() {
        return Err(ProofError::Refused("fresh"));
    }
    let storage = sha256_hex(expected.as_bytes());
    let source = source_deck(&storage);
    let row = fresh_row(&source, &storage)?;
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
        super::super::sid("provenance/fresh")?,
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
    Ok(AdmittedFresh {
        admission: ClaimAdmission {
            claim: 10,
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
        projections: vec!["projection/fresh".into()],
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
        "sim-world-inputs-v1\ndomain fresh/{name} . installed .\nmember fresh/{name} registry {name} {version} . {storage} registry source\n",
        name = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// One fresh row, using the catalog's length-prefixed identity.
fn fresh_row(source: &str, storage: &str) -> Result<DiscoveredDefinition, ProofError> {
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
    let (project, change) = succession_subject(fields)?;
    let [first, second] = exact_pair(fields, "fresh", "world/fresh-v1")?;
    let retained = observed_line(first)?;
    if retained != observed_line(second)? {
        return None;
    }
    Some((retained, law_line(&change, &project)))
}

fn succession_subject(fields: &[(Symbol, Datum)]) -> Option<(String, String)> {
    let Datum::Vector(rows) = field(fields, "succession")? else {
        return None;
    };
    if rows.is_empty() {
        return None;
    }
    let mut project = None;
    let mut change = None;
    for record in rows {
        let row = node_fields(record, "world/succession-v1")?;
        let found_project = one_line(&string_field(row, "project")?)?;
        let found_change = one_line(&string_field(row, "change")?)?;
        if project.as_ref().is_some_and(|kept| kept != &found_project) {
            return None;
        }
        if change.as_ref().is_some_and(|kept| kept != &found_change) {
            return None;
        }
        project = Some(found_project);
        change = Some(found_change);
    }
    Some((project?, change?))
}

fn one_line(value: &str) -> Option<String> {
    if value.is_empty() || value.bytes().any(|byte| byte == b'\n' || byte == b'\r') {
        None
    } else {
        Some(value.to_owned())
    }
}

fn law_line(change: &str, project: &str) -> String {
    format!(
        "change {change}\nproject {project}\nlinux native\nresident true\nseal unclaimed\nsuccession native"
    )
}

fn observed_line(record: &[(Symbol, Datum)]) -> Option<String> {
    let change = one_line(&string_field(record, "change")?)?;
    let project = one_line(&string_field(record, "project")?)?;
    let linux = one_line(&string_field(record, "linux")?)?;
    let resident = bool_field(record, "resident")?;
    let seal = one_line(&string_field(record, "seal")?)?;
    let succession = one_line(&string_field(record, "succession")?)?;
    Some(format!(
        "change {change}\nproject {project}\nlinux {linux}\nresident {resident}\nseal {seal}\nsuccession {succession}",
        resident = flag_text(resident),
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
