// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 5 admission for the protected-use law.
//!
//! The two byte sequences are the protected-use observation and the
//! compiled producer, issuer, grant, purpose, installed use, and shape
//! for the succession subject. A mismatch is not stamped passing. The
//! subject is the occurrence. The result is `completion/claim-5`. This
//! module does not admit claims 6 through 25 and does not read the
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

const SCOPE: &str = "completion/claim-5";
const PROOF: &str = "claim-5-protected-use";
const RESULT: &str = "completion/claim-5";

/// Catalog, revocation, and the one claim-5 admission.
pub(crate) struct AdmittedProtected {
    /// Admitted claim 5 evidence.
    pub admission: ClaimAdmission,
    /// Catalog that admitted it, with that checker current.
    pub checks: CheckerCatalog,
}

/// Admits claim 5 when `retained` and `expected` are the same use line.
///
/// # Errors
/// Returns an error when the bytes differ, the source deck is refused, or
/// the catalog will not reuse the receipt.
pub(crate) fn admit(occurrence: &str, bundle: &Datum) -> Result<AdmittedProtected, ProofError> {
    let Some((retained, expected)) = installed_use(occurrence, bundle) else {
        return Err(ProofError::Refused("protected-use"));
    };
    if retained.is_empty() || retained.as_bytes() != expected.as_bytes() {
        return Err(ProofError::Refused("protected-use"));
    }
    let storage = sha256_hex(expected.as_bytes());
    let source = source_deck(&storage);
    let row = protected_row(&source, &storage)?;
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
        super::super::sid("provenance/protected-use")?,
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
    Ok(AdmittedProtected {
        admission: ClaimAdmission {
            claim: 5,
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
        projections: vec!["projection/protected-use".into()],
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
        "sim-world-inputs-v1\ndomain protected/{name} . installed .\nmember protected/{name} registry {name} {version} . {storage} registry source\n",
        name = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// One protected-use row, using the catalog's length-prefixed identity.
fn protected_row(source: &str, storage: &str) -> Result<DiscoveredDefinition, ProofError> {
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
    let record = one_protected(fields)?;
    let observed = observed_line(record)?;
    let expected = law_line(&project, &change);
    Some((observed, expected))
}

/// Bind the submitted row to the producer's append on this exact succession.
/// The checker input includes the four identities established by installed
/// production, so a change of artifact or grant also changes the proof leaf.
fn installed_use(occurrence: &str, bundle: &Datum) -> Option<(String, String)> {
    let original = crate::stage_one::read_succession()?;
    if crate::succeed::occurrence_of(&original) != occurrence {
        return None;
    }
    let saved = crate::completion::native_bundle_from_log(&original).ok()?;
    let owner = one_protected(node_fields(&saved, "world/linux-native-v1")?)?;
    let submitted = one_protected(node_fields(bundle, "world/linux-native-v1")?)?;
    if owner != submitted {
        return None;
    }
    let (mut retained, mut expected) = scope_lines(bundle)?;
    for role in ["credential", "qualification", "artifact", "grant-id"] {
        let id = string_field(owner, role)?;
        if id.len() != 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let line = format!("\n{role} {id}");
        retained.push_str(&line);
        expected.push_str(&line);
    }
    Some((retained, expected))
}

fn observed_line(record: &[(Symbol, Datum)]) -> Option<String> {
    let project = string_field(record, "project")?;
    let change = string_field(record, "change")?;
    let producer = string_field(record, "producer")?;
    let issuer = string_field(record, "issuer")?;
    let grant = string_field(record, "grant")?;
    let purpose = string_field(record, "purpose")?;
    let installed = string_field(record, "installed-use")?;
    let shape = string_field(record, "shape")?;
    if project.is_empty()
        || change.is_empty()
        || producer.is_empty()
        || issuer.is_empty()
        || grant.is_empty()
        || purpose.is_empty()
        || installed.is_empty()
        || shape.is_empty()
    {
        return None;
    }
    Some(format!(
        "project {project}\nchange {change}\nproducer {producer}\nissuer {issuer}\ngrant {grant}\npurpose {purpose}\ninstalled-use {installed}\nshape {shape}"
    ))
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
        let found_project = string_field(row, "project")?;
        let found_change = string_field(row, "change")?;
        if found_project.is_empty() || found_change.is_empty() {
            return None;
        }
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

fn one_protected(fields: &[(Symbol, Datum)]) -> Option<&[(Symbol, Datum)]> {
    let Datum::Vector(records) = field(fields, "protected")? else {
        return None;
    };
    if records.len() != 1 {
        return None;
    }
    node_fields(&records[0], "world/protected-use-v1")
}

fn law_line(project: &str, change: &str) -> String {
    format!(
        "project {project}\nchange {change}\nproducer {producer}\nissuer {issuer}\ngrant {grant}\npurpose {purpose}\ninstalled-use {installed}\nshape {shape}",
        producer = crate::product::protected::PROTECTED_PRODUCER,
        issuer = crate::product::protected::PRIVATE_ISSUER,
        grant = crate::product::protected::PURPOSE_AUTHORITY,
        purpose = crate::product::protected::PRODUCT_PURPOSE,
        installed = crate::product::protected::PRODUCT_PURPOSE,
        shape = crate::provider::config_symbol().as_qualified_str(),
    )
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
