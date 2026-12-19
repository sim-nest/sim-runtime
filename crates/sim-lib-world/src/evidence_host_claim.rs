// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 14 admission for the quiet host counters.
//!
//! The two byte sequences are the succession host line and the compiled
//! host law. A mismatch is not stamped passing. The subject is the
//! occurrence. The result is `completion/claim-14`. This module does not
//! admit claims 15 through 25 and does not read the profile tokens, the
//! image counts, the quiet counters, the fresh line, the recovery record,
//! the second-pass line, the stage observation, a stage log line, the
//! protected-use line, the delivery line, the land pair, the closure, or
//! the package line. It does not clear `claim 20 support-9`.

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

const SCOPE: &str = "completion/claim-14";
const PROOF: &str = "claim-14-host";
const RESULT: &str = "completion/claim-14";

/// Catalog, revocation, and the one claim-14 admission.
pub(crate) struct AdmittedHost {
    /// Admitted claim 14 evidence.
    pub admission: ClaimAdmission,
    /// Catalog that admitted it, with that checker current.
    pub checks: CheckerCatalog,
}

/// Admits claim 14 when `retained` and `expected` are the same host line.
///
/// # Errors
/// Returns an error when the bytes differ, the source deck is refused, or
/// the catalog will not reuse the receipt.
pub(crate) fn admit(occurrence: &str, bundle: &Datum) -> Result<AdmittedHost, ProofError> {
    let Some((retained, expected)) = scope_lines(bundle) else {
        return Err(ProofError::Refused("host"));
    };
    if retained.is_empty() || retained.as_bytes() != expected.as_bytes() {
        return Err(ProofError::Refused("host"));
    }
    let storage = sha256_hex(expected.as_bytes());
    let source = source_deck(&storage);
    let row = host_row(&source, &storage)?;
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
        super::super::sid("provenance/host")?,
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
    Ok(AdmittedHost {
        admission: ClaimAdmission {
            claim: 14,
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
        projections: vec!["projection/host".into()],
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
        "sim-world-inputs-v1\ndomain host/{name} . installed .\nmember host/{name} registry {name} {version} . {storage} registry source\n",
        name = env!("CARGO_PKG_NAME"),
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// One host row, using the catalog's length-prefixed identity.
fn host_row(source: &str, storage: &str) -> Result<DiscoveredDefinition, ProofError> {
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
    let Datum::Vector(rows) = field(fields, "succession")? else {
        return None;
    };
    if rows.is_empty() {
        return None;
    }
    let mut retained = None;
    for record in rows {
        let row = node_fields(record, "world/succession-v1")?;
        let line = observed_line(row)?;
        if retained.as_ref().is_some_and(|kept| kept != &line) {
            return None;
        }
        retained = Some(line);
    }
    Some((retained?, law_line()))
}

fn law_line() -> String {
    "\
effects 0
subprocesses 0
resident true"
        .to_owned()
}

fn observed_line(row: &[(Symbol, Datum)]) -> Option<String> {
    let effects = count_text(row, "effects")?;
    let subprocesses = count_text(row, "subprocesses")?;
    let resident = resident_text(row)?;
    Some(format!(
        "effects {effects}\nsubprocesses {subprocesses}\nresident {resident}"
    ))
}

fn count_text(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name)? {
        Datum::Number(value) => {
            let token = value.canonical.as_str();
            if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            Some(token.to_owned())
        }
        _ => None,
    }
}

fn resident_text(fields: &[(Symbol, Datum)]) -> Option<String> {
    match field(fields, "resident")? {
        Datum::Bool(true) => Some("true".to_owned()),
        Datum::Bool(false) => Some("false".to_owned()),
        _ => None,
    }
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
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
