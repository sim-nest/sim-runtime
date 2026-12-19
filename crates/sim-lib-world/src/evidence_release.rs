// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 1 admission for the installed package line.
//!
//! The admission reads the package line from each succession begin field
//! and compares it with the line formed from this binary's compiled name
//! and version. The caller supplies neither sequence. A mismatch is not stamped passing. The subject is the
//! occurrence. The result is `completion/claim-1`. This module does not
//! admit claims 2 through 25 and does not derive a seal.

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

#[path = "evidence_change_claim.rs"]
pub(crate) mod change_claim;
#[path = "change_proof.rs"]
pub(crate) mod change_proof;
#[path = "evidence_closure_claim.rs"]
pub(crate) mod closure_claim;
#[path = "evidence_cold_claim.rs"]
pub(crate) mod cold_claim;
#[path = "evidence_custody_claim.rs"]
pub(crate) mod custody_claim;
#[path = "evidence_delivery_claim.rs"]
pub(crate) mod delivery_claim;
#[path = "evidence_fresh_claim.rs"]
pub(crate) mod fresh_claim;
#[path = "evidence_host_claim.rs"]
pub(crate) mod host_claim;
#[path = "evidence_image_claim.rs"]
pub(crate) mod image_claim;
#[path = "evidence_journal_claim.rs"]
pub(crate) mod journal_claim;
#[path = "evidence_preserve_claim.rs"]
pub(crate) mod preserve_claim;
#[path = "evidence_profile_claim.rs"]
pub(crate) mod profile_claim;
#[path = "evidence_protected_claim.rs"]
pub(crate) mod protected_claim;
#[path = "evidence_quiet_claim.rs"]
pub(crate) mod quiet_claim;
#[path = "evidence_recover_claim.rs"]
pub(crate) mod recover_claim;
#[path = "evidence_refusal_claim.rs"]
pub(crate) mod refusal_claim;
#[path = "evidence_replay_claim.rs"]
pub(crate) mod replay_claim;
#[path = "evidence_review_claim.rs"]
pub(crate) mod review_claim;
#[path = "evidence_seal_claim.rs"]
pub(crate) mod seal_claim;
#[path = "evidence_second_claim.rs"]
pub(crate) mod second_claim;
#[path = "evidence_stage_claim.rs"]
pub(crate) mod stage_claim;
#[path = "evidence_stop_claim.rs"]
pub(crate) mod stop_claim;
#[path = "evidence_subject_claim.rs"]
pub(crate) mod subject_claim;
#[path = "evidence_warm_claim.rs"]
pub(crate) mod warm_claim;

const SCOPE: &str = "completion/claim-1";
const PROOF: &str = "claim-1-source";
const RESULT: &str = "completion/claim-1";

/// Catalog, revocation, and the one claim-1 admission.
pub(crate) struct InstalledClaim {
    /// Admitted claim 1 evidence.
    pub admission: ClaimAdmission,
    /// Catalog that admitted it, with that checker current.
    pub checks: CheckerCatalog,
}

/// Admits claim 1 when `retained` and `compiled` are the same non-empty line.
///
/// # Errors
/// Returns an error when the lines differ, the source deck is refused, or
/// the catalog will not reuse the receipt.
pub(crate) fn admit(occurrence: &str, bundle: &Datum) -> Result<InstalledClaim, ProofError> {
    let Some(retained) = retained_line(bundle) else {
        return Err(ProofError::Refused("package-line"));
    };
    let expected = compiled_package_line();
    if retained.is_empty() || retained != expected {
        return Err(ProofError::Refused("package-line"));
    }
    let storage = sha256_hex(expected.as_bytes());
    let version = env!("CARGO_PKG_VERSION");
    let source = source_deck(version, &storage);
    // sim-lib-roadmap-runner 0.3.0 keeps discovery private and recomputes it
    // from this text during admission. The row below is that same member.
    let package = package_row(&source, &storage)?;
    let subject: CheckedSubjectId = super::sid(occurrence)?;
    let scope: CheckScopeId = super::sid(SCOPE)?;
    let policy: PolicyId = super::sid("policy/catalog")?;
    let leaf = ProofLeaf::ArtifactEquality {
        name: PROOF.into(),
        left: retained.as_bytes().to_vec(),
        right: expected.as_bytes().to_vec(),
    };
    let selected = [&package];
    let template = claim(
        &subject,
        &scope,
        &policy,
        &source,
        &package.semantic,
        &package.domain,
        super::sid("receipt/unused")?,
    );
    let bound = super::closure::input_closure(&leaf, &template, &selected)?;
    let binding = super::checker_binding_for(SCOPE)?;
    let invocation = binding
        .instantiate(
            super::sid("code/catalog")?,
            super::sid("pack/catalog")?,
            subject.clone(),
            scope.clone(),
            bound,
        )
        .map_err(|error| ProofError::Invalid(error.to_string()))?;
    let receipt = CheckerReceipt::passing(
        &invocation,
        super::sid(RESULT)?,
        EvidenceGrade::Release,
        super::sid("provenance/installed-source")?,
        policy.clone(),
        super::sid("support/checker")?,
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
            &package.semantic,
            &package.domain,
            checker.clone(),
        ),
        |_| RevocationStatus::Current,
    )?;
    let mut revocations = BTreeMap::new();
    revocations.insert(checker.clone(), RevocationStatus::Current);
    Ok(InstalledClaim {
        admission: ClaimAdmission {
            claim: 1,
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
        projections: vec!["projection/package".into()],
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

fn source_deck(version: &str, storage: &str) -> String {
    format!(
        "sim-world-inputs-v1\ndomain package/sim-lib-world . installed .\nmember package/sim-lib-world registry {name} {version} . {storage} registry source\n",
        name = env!("CARGO_PKG_NAME"),
    )
}

/// One registry package row, using the catalog's length-prefixed identity.
fn package_row(source: &str, storage: &str) -> Result<DiscoveredDefinition, ProofError> {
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

pub(crate) fn retained_package_line(begin: &str) -> Option<String> {
    let name = env!("CARGO_PKG_NAME");
    let mut found = None;
    for part in package_components(begin)? {
        if !package_name_adjacent(part, name) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(part.to_owned());
    }
    found
}

/// Splits `begin` on the exact delimiter `; `.
///
/// A semicolon that is not followed by a space is refused. Shifting that
/// space onto the previous component would otherwise glue `;package` into
/// one token and hide an earlier package entry.
fn package_components(begin: &str) -> Option<Vec<&str>> {
    let mut rest = begin;
    let mut parts = Vec::new();
    loop {
        match rest.find(';') {
            Some(index) => {
                if !rest[index..].starts_with("; ") {
                    return None;
                }
                parts.push(&rest[..index]);
                rest = &rest[index + 2..];
            }
            None => {
                parts.push(rest);
                break;
            }
        }
    }
    Some(parts)
}

fn package_name_adjacent(part: &str, name: &str) -> bool {
    let mut previous: Option<&str> = None;
    for token in part.split_whitespace() {
        if let Some(prior) = previous
            && prior.eq_ignore_ascii_case("package")
            && token.eq_ignore_ascii_case(name)
        {
            return true;
        }
        previous = Some(token);
    }
    false
}

pub(crate) fn compiled_package_line() -> String {
    format!(
        "package {} {} registry",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    )
}

/// Package line read from every succession begin field.
///
/// Rows that are not `world/succession-v1` are skipped. A missing begin, a
/// missing package component, or two different package lines return nothing.
pub(crate) fn retained_line(bundle: &Datum) -> Option<String> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let Datum::Vector(records) = field(fields, "succession")? else {
        return None;
    };
    let mut found = None;
    let mut saw = false;
    for record in records {
        let Some(row) = node_fields(record, "world/succession-v1") else {
            continue;
        };
        saw = true;
        let begin = string_field(row, "begin")?;
        let line = retained_package_line(&begin)?;
        if found.as_ref().is_some_and(|kept| kept != &line) {
            return None;
        }
        found = Some(line);
    }
    if saw { found } else { None }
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
