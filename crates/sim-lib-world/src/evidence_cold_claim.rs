// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 22 admission for the cold-stage line.
//!
//! The two byte sequences are the cold line this function reads from the
//! cold-stage records and the compiled cold law it holds. The caller does
//! not supply either sequence. A mismatch is not stamped passing. The subject
//! is the occurrence. The result is `completion/claim-22`. This module does
//! not admit claims 23 through 25 and does not read the stage-one refusal
//! line, the stop detail, the preserve detail, the replay record, the journal
//! export, the warm marks, the seal count, the host counters, the profile
//! tokens, the image counts, the quiet counters, the fresh line, the recovery
//! record, the second-pass line, the stage observation, a stage log line, the
//! protected-use line, the delivery line, the land pair, the closure, or the
//! package line. It does not clear `claim 20 support-9` or `claim 21 support-10`.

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

const SCOPE: &str = "completion/claim-22";
const PROOF: &str = "claim-22-cold";
const RESULT: &str = "completion/claim-22";

/// Catalog, revocation, and the one claim-22 admission.
pub(crate) struct AdmittedCold {
    /// Admitted claim 22 evidence.
    pub admission: ClaimAdmission,
    /// Catalog that admitted it, with that checker current.
    pub checks: CheckerCatalog,
}

/// Admits claim 22 when the cold-stage fields match this function's law.
///
/// The retained line and the compiled law are read here. A caller cannot
/// supply either byte sequence. A missing cold-stage row, a gap, a disagreement,
/// or a different line is refused.
///
/// # Errors
/// Returns an error when the cold-stage records do not match the law, the
/// source deck is refused, or the catalog will not reuse the receipt.
pub(crate) fn admit(occurrence: &str, bundle: &Datum) -> Result<AdmittedCold, ProofError> {
    let Some((retained, expected)) = observed_cold(occurrence, bundle) else {
        return Err(ProofError::Refused("cold"));
    };
    if retained.is_empty() || retained.as_bytes() != expected.as_bytes() {
        return Err(ProofError::Refused("cold"));
    }
    let storage = sha256_hex(expected.as_bytes());
    let source = source_deck(&storage);
    let row = cold_member(&source, &storage)?;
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
        super::super::sid("provenance/cold")?,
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
    Ok(AdmittedCold {
        admission: ClaimAdmission {
            claim: 22,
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

/// Cold line read from the cold-stage records, before the law comparison.
///
/// Every row must be `world/cold-stage-v1`. The basis token, the scripted
/// token, and the reuse-disabled flag must agree. A gap, a missing field, or
/// a line this law will not hold returns nothing. This function does not call
/// the cold command and does not read the occurrence or the basis counts.
pub(crate) fn retained_line(bundle: &Datum) -> Option<String> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let Datum::Vector(rows) = field(fields, "cold-stage")? else {
        return None;
    };
    if rows.is_empty() {
        return None;
    }
    let mut retained = None;
    for record in rows {
        let row = node_fields(record, "world/cold-stage-v1")?;
        let line = observed_line(row)?;
        if retained.as_ref().is_some_and(|kept| kept != &line) {
            return None;
        }
        retained = Some(line);
    }
    retained
}

/// Compiled cold-stage law. This is not read from a cold-stage record.
pub(crate) fn law_line() -> String {
    "basis refused\nscripted refused\nreuse-disabled true".to_owned()
}

/// Older succession blocks contain only the refusal fields, since they
/// cannot include their own digest. Every submitted field must agree with
/// the cold owner's verified execution for the final occurrence.
fn observed_cold(occurrence: &str, bundle: &Datum) -> Option<(String, String)> {
    let retained = retained_line(bundle)?;
    let (_, observed) = crate::completion::NativeStageProof::observations_for(occurrence);
    let stage = observed?.stage;
    let record = crate::prove_command::cold_stage_record(occurrence, &stage);
    let actual = node_fields(&record, "world/cold-stage-v1")?;
    let Datum::Vector(rows) = field(node_fields(bundle, "world/linux-native-v1")?, "cold-stage")?
    else {
        return None;
    };
    for row in rows {
        if !node_fields(row, "world/cold-stage-v1")?
            .iter()
            .all(|pair| actual.contains(pair))
        {
            return None;
        }
    }
    let owner = stage.bond_hex();
    Some((
        format!("{retained}\nexecution {owner}"),
        format!("{}\nexecution {owner}", law_line()),
    ))
}

fn observed_line(row: &[(Symbol, Datum)]) -> Option<String> {
    let basis = string_field(row, "basis")?;
    let scripted = string_field(row, "scripted")?;
    let reuse = flag_text(row, "reuse-disabled")?;
    if !plain_token(&basis) || !plain_token(&scripted) || !plain_token(&reuse) {
        return None;
    }
    Some(format!(
        "basis {basis}\nscripted {scripted}\nreuse-disabled {reuse}"
    ))
}

fn flag_text(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name)? {
        Datum::Bool(true) => Some("true".to_owned()),
        Datum::Bool(false) => Some("false".to_owned()),
        _ => None,
    }
}

fn plain_token(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b';')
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
        projections: vec!["projection/cold".into()],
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
        "sim-world-inputs-v1\ndomain cold/{name} . installed .\nmember cold/{name} registry {name} {version} . {storage} registry source\n",
        name = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// One cold row, using the catalog's length-prefixed identity.
fn cold_member(source: &str, storage: &str) -> Result<DiscoveredDefinition, ProofError> {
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
