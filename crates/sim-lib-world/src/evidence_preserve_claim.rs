// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 19 admission for the preserve converge detail.
//!
//! The two byte sequences are the preserve detail this function reads from
//! the converge records and the compiled preserve law it holds. The caller
//! does not supply either sequence. A mismatch is not stamped passing.
//! The subject is the occurrence. The result is `completion/claim-19`.
//! This module does not admit claims 20 through 25 and does not read the
//! journal export, the replay record, the warm marks, the seal count, the
//! host counters, the profile tokens, the image counts, the quiet counters,
//! the fresh line, the recovery record, the second-pass line, the stage
//! observation, a stage log line, the protected-use line, the delivery
//! line, the land pair, the closure, or the package line. It does not
//! compare invokes, effects, resident, or the case token as this law. It
//! does not clear `claim 20 support-9`.

use std::collections::BTreeMap;

use sim_conformance_evidence::{
    CheckScopeId, CheckedSubjectId, CheckerReceipt, CheckerReceiptId, EvidenceGrade, PolicyId,
    RevocationStatus,
};
use sim_kernel::{Datum, Symbol};
use sim_lib_roadmap_runner::{
    DiscoveredDefinition, EvidenceClaim, ProofCatalog, ProofError, ProofLeaf,
    RetainedCheckerReceipt,
};

use crate::completion::{CheckerCatalog, ClaimAdmission};

const SCOPE: &str = "completion/claim-19";
const PROOF: &str = "claim-19-preserve";
const RESULT: &str = "completion/claim-19";

/// Catalog, revocation, and the one claim-19 admission.
pub(crate) struct AdmittedPreserve {
    /// Admitted claim 19 evidence.
    pub admission: ClaimAdmission,
    /// Catalog that admitted it, with that checker current.
    pub checks: CheckerCatalog,
}

/// Admits claim 19 when the preserve detail matches this function's law.
///
/// The retained detail and the compiled law are read here. A caller cannot
/// supply either byte sequence. A missing preserve row, a gap, a missing
/// detail, a disagreement, or a different detail is refused.
///
/// # Errors
/// Returns an error when the converge records do not match the law, the
/// source deck is refused, or the catalog will not reuse the receipt.
pub(crate) fn admit(occurrence: &str, bundle: &Datum) -> Result<AdmittedPreserve, ProofError> {
    let Some(retained) = retained_line(bundle) else {
        return Err(ProofError::Refused("preserve"));
    };
    let expected = law_line();
    if retained.is_empty() || retained.as_bytes() != expected.as_bytes() {
        return Err(ProofError::Refused("preserve"));
    }
    let storage = sha256_hex(expected.as_bytes());
    let source = source_deck(&storage);
    let row = preserve_row(&source, &storage)?;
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
        super::super::sid("provenance/preserve")?,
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
    Ok(AdmittedPreserve {
        admission: ClaimAdmission {
            claim: 19,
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

/// Preserve detail read from the converge records, before the law comparison.
///
/// Every row must be `world/converge-v1`. Only a `preserve` case supplies
/// the detail. A native row is skipped. Rows that disagree, a missing
/// detail, or a detail this law will not hold return nothing. This function
/// does not call the converge command.
pub(crate) fn retained_line(bundle: &Datum) -> Option<String> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let Datum::Vector(rows) = field(fields, "converge")? else {
        return None;
    };
    if rows.is_empty() {
        return None;
    }
    let mut retained = None;
    for record in rows {
        let row = node_fields(record, "world/converge-v1")?;
        let case = string_field(row, "case")?;
        if case != "preserve" {
            continue;
        }
        let detail = string_field(row, "detail")?;
        if !detail_text(&detail) {
            return None;
        }
        if retained.as_ref().is_some_and(|kept| kept != &detail) {
            return None;
        }
        retained = Some(detail);
    }
    retained
}

/// Compiled preserve law. This is not read from a converge record.
pub(crate) fn law_line() -> String {
    "self-approval held 1 uncertain 1 same 1 later uncertain".to_owned()
}

fn detail_text(detail: &str) -> bool {
    !detail.is_empty()
        && detail
            .bytes()
            .all(|byte| byte == b' ' || (byte.is_ascii_graphic() && byte != b';'))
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
        projections: vec!["projection/preserve".into()],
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
        "sim-world-inputs-v1\ndomain preserve/{name} . installed .\nmember preserve/{name} registry {name} {version} . {storage} registry source\n",
        name = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// One preserve row, using the catalog's length-prefixed identity.
fn preserve_row(source: &str, storage: &str) -> Result<DiscoveredDefinition, ProofError> {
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
