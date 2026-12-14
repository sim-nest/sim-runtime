// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 1 admission for the installed package line.
//!
//! The two byte sequences are the package line retained in the succession
//! begin field and the line formed from this binary's compiled name and
//! version. A mismatch is not stamped passing. The subject is the
//! occurrence. The result is `completion/claim-1`. This module does not
//! admit claims 2 through 25 and does not derive a seal.

use std::collections::BTreeMap;

use sim_conformance_evidence::{
    CheckScopeId, CheckedSubjectId, CheckerReceipt, CheckerReceiptId, EvidenceGrade, PolicyId,
    RevocationStatus,
};
use sim_lib_roadmap_runner::{
    DiscoveredDefinition, EvidenceClaim, ProofCatalog, ProofError, ProofLeaf,
    RetainedCheckerReceipt,
};

use crate::completion::{CheckerCatalog, ClaimAdmission};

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
pub(crate) fn admit(
    occurrence: &str,
    retained: &[u8],
    compiled: &[u8],
) -> Result<InstalledClaim, ProofError> {
    if retained.is_empty() || retained != compiled {
        return Err(ProofError::Refused("package-line"));
    }
    let package_line =
        std::str::from_utf8(compiled).map_err(|_| ProofError::Refused("package-line"))?;
    let version = env!("CARGO_PKG_VERSION");
    let expected = format!("package {} {version} registry", env!("CARGO_PKG_NAME"));
    if package_line != expected {
        return Err(ProofError::Refused("package-line"));
    }
    let storage = sha256_hex(compiled);
    let source = source_deck(version, &storage);
    // sim-lib-roadmap-runner 0.3.0 keeps discovery private and recomputes it
    // from this text during admission. The row below is that same member.
    let package = package_row(&source, &storage)?;
    let subject: CheckedSubjectId = super::sid(occurrence)?;
    let scope: CheckScopeId = super::sid(SCOPE)?;
    let policy: PolicyId = super::sid("policy/catalog")?;
    let leaf = ProofLeaf::ArtifactEquality {
        name: PROOF.into(),
        left: retained.to_vec(),
        right: compiled.to_vec(),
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
