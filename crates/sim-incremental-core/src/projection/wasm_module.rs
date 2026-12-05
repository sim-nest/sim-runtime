// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Closed wasm admission over bytes this crate parses.
//!
//! The issuer reads the module header, import section, and start section,
//! refuses ambient imports and unqualified runtime limits, then issues a
//! checker receipt for those measured fields. Qualification re-reads that
//! receipt. This module does not instantiate wasm.

use sim_conformance_core::{
    CheckArgument, CheckInputClosureId, CheckTemplate, CheckerBinding, CheckerResultId, CommandId,
    ConformancePackId, EnvironmentPolicyId, EvidenceGrade, EvidenceProvenanceId, EvidenceSetId,
    LiveCheckerAuthority, LiveCheckerOwner, OutputShapeId, OwnerBindingId, PolicyId, ProofCodeId,
    RevocationSourceId, WorkingDirectoryPolicyId,
};
use sim_kernel::{ContentId, Datum, Symbol};

use super::{
    DeterministicImportManifest, ExecutionSemantics, ProjectorPolicy, ProjectorQualification,
    QualifiedRuntime,
    admission::{self, ClosedWasmEvidence, ProjectorQualificationVerifier, QualificationError},
};

/// Admission of one closed wasm module, held with the checker owner that
/// issued its receipt.
///
/// [`Self::issue`] parses the module, refuses a forbidden or mismatched
/// import, and refuses a zero fuel or memory ceiling before it boots a
/// checker. The receipt runtime is this parser. Its code is the content
/// identity of this source file. Import names are stored in canonical order.
/// This parser does not evaluate numeric values and does not create an
/// instance, so those two flags stay false. A caller cannot supply the
/// runtime or its flags. [`Self::qualify`] re-reads that receipt against
/// the policy it is given. [`Self::drop_owner`] retires the owner; the next
/// `qualify` fails because the checker owner is not live.
///
/// The receipt binds the parsed bytes, imports, start index, measured
/// runtime, and budgets. It does not instantiate the module, and
/// [`super::ProjectionEngine::project`] does not dispatch one.
#[derive(Debug)]
pub struct ClosedWasmAdmission {
    owner: Option<LiveCheckerOwner>,
    authority: LiveCheckerAuthority,
    evidence: ClosedWasmEvidence,
}

impl ClosedWasmAdmission {
    /// Parses `module` and admits it under `policy` and the measured runtime.
    ///
    /// # Errors
    /// Returns the parser or policy refusal, or a checker failure while
    /// issuing the receipt. A refusal returns before a receipt exists.
    pub fn issue(module: &[u8], policy: &ProjectorPolicy) -> Result<Self, QualificationError> {
        let parsed = parse_module(module)?;
        for import in &parsed.imports {
            if admission::is_forbidden_import(import) {
                return Err(QualificationError::ForbiddenImport(import.clone()));
            }
        }
        let imports = DeterministicImportManifest {
            imports: parsed.imports,
        };
        if imports != policy.imports {
            return Err(QualificationError::ImportManifestMismatch);
        }
        let runtime = measured_runtime()?;
        if policy.budgets.max_fuel == 0 || policy.budgets.max_memory_bytes == 0 {
            return Err(QualificationError::RuntimeBudgetsUnenforced);
        }
        let module_id = Datum::Bytes(module.to_vec())
            .content_id()
            .map_err(|error| QualificationError::CanonicalPolicy(error.to_string()))?;
        let (owner, authority, receipt) = issue_receipt(
            &module_id,
            &imports,
            &runtime,
            parsed.start,
            policy.budgets.max_fuel,
            policy.budgets.max_memory_bytes,
        )?;
        let admission = Self {
            owner: Some(owner),
            authority,
            evidence: ClosedWasmEvidence {
                module: module_id,
                imports,
                runtime,
                start: parsed.start,
                fuel: policy.budgets.max_fuel,
                memory: policy.budgets.max_memory_bytes,
                receipt,
            },
        };
        admission.qualify(policy)?;
        Ok(admission)
    }

    /// Re-reads the measured module against `policy`.
    ///
    /// # Errors
    /// Returns [`QualificationError::CheckerUnavailable`] when the owner has
    /// been dropped. Also returns the verifier's import, semantic, budget,
    /// scope, or subject refusal when `policy` or the measured fields no
    /// longer match the receipt.
    pub fn qualify(
        &self,
        policy: &ProjectorPolicy,
    ) -> Result<ProjectorQualification, QualificationError> {
        if self.owner.is_none() {
            return Err(QualificationError::CheckerUnavailable(
                "checker owner is not live".to_owned(),
            ));
        }
        ProjectorQualificationVerifier::closed_wasm(policy, &self.evidence, &self.authority)
    }

    /// Drops the checker owner that keeps the receipt current.
    pub fn drop_owner(&mut self) {
        self.owner.take();
    }
}

/// Runtime identity of this parser.
///
/// The code is the content identity of this source file. Import order is
/// canonical because the parsed names are stored in a `BTreeSet`. Numeric
/// evaluation and instance creation are absent, so those semantics stay
/// false and are not caller inputs.
pub(crate) fn measured_runtime() -> Result<QualifiedRuntime, QualificationError> {
    let code = Datum::String(include_str!("wasm_module.rs").to_owned())
        .content_id()
        .map_err(|error| QualificationError::CanonicalPolicy(error.to_string()))?;
    Ok(QualifiedRuntime {
        code,
        semantics: ExecutionSemantics {
            id: "projection/closed-wasm-parser-v1".to_owned(),
            canonical_nan: false,
            canonical_collections: true,
            fresh_instance: false,
        },
    })
}

struct ParsedModule {
    imports: std::collections::BTreeSet<String>,
    start: Option<u32>,
}

fn parse_module(bytes: &[u8]) -> Result<ParsedModule, QualificationError> {
    if bytes.len() < 8
        || bytes[0..4] != [0x00, 0x61, 0x73, 0x6d]
        || bytes[4..8] != [0x01, 0x00, 0x00, 0x00]
    {
        return Err(QualificationError::IncompleteImportManifest);
    }
    let mut cursor = 8;
    let mut saw_import = false;
    let mut saw_start = false;
    let mut imports = std::collections::BTreeSet::new();
    let mut start = None;
    while cursor < bytes.len() {
        let id = bytes[cursor];
        cursor += 1;
        let length_error = if id == 8 {
            QualificationError::StartBehaviorUnchecked
        } else {
            QualificationError::IncompleteImportManifest
        };
        let (size, next) = read_leb_u32(bytes, cursor, length_error)?;
        cursor = next;
        let Some(end) = cursor.checked_add(size as usize) else {
            return Err(section_bound_error(id));
        };
        if end > bytes.len() {
            return Err(section_bound_error(id));
        }
        let payload = &bytes[cursor..end];
        cursor = end;
        match id {
            2 => {
                if saw_import {
                    return Err(QualificationError::IncompleteImportManifest);
                }
                saw_import = true;
                imports = parse_imports(payload)?;
            }
            8 => {
                if saw_start {
                    return Err(QualificationError::IncompleteImportManifest);
                }
                saw_start = true;
                start = Some(parse_start(payload)?);
            }
            _ => {}
        }
    }
    Ok(ParsedModule { imports, start })
}

fn section_bound_error(id: u8) -> QualificationError {
    if id == 8 {
        QualificationError::StartBehaviorUnchecked
    } else {
        QualificationError::IncompleteImportManifest
    }
}

fn parse_imports(payload: &[u8]) -> Result<std::collections::BTreeSet<String>, QualificationError> {
    let (count, mut cursor) =
        read_leb_u32(payload, 0, QualificationError::IncompleteImportManifest)?;
    let mut imports = std::collections::BTreeSet::new();
    for _ in 0..count {
        let (module, next) = read_name(payload, cursor)?;
        let (field, next) = read_name(payload, next)?;
        cursor = parse_import_descriptor(payload, next)?;
        imports.insert(format!("{module}/{field}"));
    }
    if cursor != payload.len() {
        return Err(QualificationError::IncompleteImportManifest);
    }
    Ok(imports)
}

fn parse_start(payload: &[u8]) -> Result<u32, QualificationError> {
    let (index, cursor) = read_leb_u32(payload, 0, QualificationError::StartBehaviorUnchecked)?;
    if cursor != payload.len() {
        return Err(QualificationError::StartBehaviorUnchecked);
    }
    Ok(index)
}

fn read_name(bytes: &[u8], at: usize) -> Result<(String, usize), QualificationError> {
    let (len, next) = read_leb_u32(bytes, at, QualificationError::IncompleteImportManifest)?;
    let Some(end) = next.checked_add(len as usize) else {
        return Err(QualificationError::IncompleteImportManifest);
    };
    if end > bytes.len() {
        return Err(QualificationError::IncompleteImportManifest);
    }
    let text = std::str::from_utf8(&bytes[next..end])
        .map_err(|_| QualificationError::IncompleteImportManifest)?;
    Ok((text.to_owned(), end))
}

fn parse_import_descriptor(bytes: &[u8], at: usize) -> Result<usize, QualificationError> {
    let kind = *bytes
        .get(at)
        .ok_or(QualificationError::IncompleteImportManifest)?;
    let next = at + 1;
    match kind {
        0x00 => {
            let (_, cursor) =
                read_leb_u32(bytes, next, QualificationError::IncompleteImportManifest)?;
            Ok(cursor)
        }
        0x01 => {
            let reftype = *bytes
                .get(next)
                .ok_or(QualificationError::IncompleteImportManifest)?;
            if reftype != 0x70 && reftype != 0x6f {
                return Err(QualificationError::IncompleteImportManifest);
            }
            parse_limits(bytes, next + 1)
        }
        0x02 => parse_limits(bytes, next),
        0x03 => {
            let valtype = *bytes
                .get(next)
                .ok_or(QualificationError::IncompleteImportManifest)?;
            if !matches!(valtype, 0x7c..=0x7f) {
                return Err(QualificationError::IncompleteImportManifest);
            }
            let mutability = *bytes
                .get(next + 1)
                .ok_or(QualificationError::IncompleteImportManifest)?;
            if mutability != 0x00 && mutability != 0x01 {
                return Err(QualificationError::IncompleteImportManifest);
            }
            Ok(next + 2)
        }
        _ => Err(QualificationError::IncompleteImportManifest),
    }
}

fn parse_limits(bytes: &[u8], at: usize) -> Result<usize, QualificationError> {
    let flags = *bytes
        .get(at)
        .ok_or(QualificationError::IncompleteImportManifest)?;
    if flags > 1 {
        return Err(QualificationError::IncompleteImportManifest);
    }
    let (_, cursor) = read_leb_u32(bytes, at + 1, QualificationError::IncompleteImportManifest)?;
    if flags == 1 {
        let (_, cursor) =
            read_leb_u32(bytes, cursor, QualificationError::IncompleteImportManifest)?;
        Ok(cursor)
    } else {
        Ok(cursor)
    }
}

fn read_leb_u32(
    bytes: &[u8],
    mut at: usize,
    overflow: QualificationError,
) -> Result<(u32, usize), QualificationError> {
    let mut result: u32 = 0;
    for shift in (0..32).step_by(7) {
        let byte = *bytes.get(at).ok_or(overflow.clone())?;
        at += 1;
        let piece = (byte & 0x7f) as u32;
        if shift == 28 && piece > 0x0f {
            return Err(overflow);
        }
        result |= piece << shift;
        if byte & 0x80 == 0 {
            return Ok((result, at));
        }
    }
    Err(overflow)
}

fn issue_receipt(
    module: &ContentId,
    imports: &DeterministicImportManifest,
    runtime: &QualifiedRuntime,
    start: Option<u32>,
    fuel: u64,
    memory: usize,
) -> Result<
    (
        LiveCheckerOwner,
        LiveCheckerAuthority,
        sim_conformance_core::LiveCheckerReceipt,
    ),
    QualificationError,
> {
    let owner = OwnerBindingId::from_text("sim-incremental-core/projection/closed-wasm")
        .map_err(|error| QualificationError::Checker(error.to_string()))?;
    let scope = admission::wasm_review_scope()?;
    let template = CheckTemplate::new(
        "sim_incremental_core::projection::wasm_module::issue".to_owned(),
        vec![
            CheckArgument::BindingSlot,
            CheckArgument::SubjectSlot,
            CheckArgument::ScopeSlot,
        ],
        WorkingDirectoryPolicyId::from_text("projection/closed-wasm-cwd-v1")
            .map_err(|error| QualificationError::Checker(error.to_string()))?,
        EnvironmentPolicyId::from_text("projection/closed-wasm-env-v1")
            .map_err(|error| QualificationError::Checker(error.to_string()))?,
        OutputShapeId::from_text("projection/closed-wasm-result-v1")
            .map_err(|error| QualificationError::Checker(error.to_string()))?,
    )
    .map_err(|error| QualificationError::Checker(error.to_string()))?;
    let binding = CheckerBinding::new(
        "projection/closed-wasm".to_owned(),
        owner,
        "issue".to_owned(),
        vec![
            ConformancePackId::from_text("projection/closed-wasm-v1")
                .map_err(|error| QualificationError::Checker(error.to_string()))?,
        ],
        OutputShapeId::from_text("projection/closed-wasm-receipt-v1")
            .map_err(|error| QualificationError::Checker(error.to_string()))?,
        RevocationSourceId::from_text("projection/closed-wasm-revocation-v1")
            .map_err(|error| QualificationError::Checker(error.to_string()))?,
        CommandId::from_text("projection/closed-wasm-validation-v1")
            .map_err(|error| QualificationError::Checker(error.to_string()))?,
        CommandId::from_text("projection/closed-wasm-docs-v1")
            .map_err(|error| QualificationError::Checker(error.to_string()))?,
        [scope.clone()].into_iter().collect(),
        template,
    )
    .map_err(|error| QualificationError::Checker(error.to_string()))?;
    let subject = admission::wasm_subject(module, imports, runtime, start, fuel, memory)?;
    let invocation = binding
        .instantiate(
            ProofCodeId::from_text("sim_incremental_core::projection::wasm_module::issue")
                .map_err(|error| QualificationError::Checker(error.to_string()))?,
            ConformancePackId::from_text("projection/closed-wasm-v1")
                .map_err(|error| QualificationError::Checker(error.to_string()))?,
            subject,
            scope,
            CheckInputClosureId::from_fields(vec![(
                Symbol::new("module"),
                admission::content_id_datum(module),
            )])
            .map_err(|error| QualificationError::Checker(error.to_string()))?,
        )
        .map_err(|error| QualificationError::Checker(error.to_string()))?;
    let generation = admission::content_id_datum(module)
        .content_id()
        .map_err(|error| QualificationError::CanonicalPolicy(error.to_string()))?;
    let policy = PolicyId::from_text("projection/closed-wasm-policy-v1")
        .map_err(|error| QualificationError::Checker(error.to_string()))?;
    let (checker_owner, issuer) = LiveCheckerOwner::boot(generation, binding, policy);
    checker_owner
        .mark_current(&invocation)
        .map_err(|error| QualificationError::CheckerUnavailable(error.to_string()))?;
    let authority = checker_owner.authority();
    let receipt = issuer
        .issue(
            invocation,
            CheckerResultId::from_text("projection/closed-wasm-passed-v1")
                .map_err(|error| QualificationError::Checker(error.to_string()))?,
            EvidenceGrade::Bootstrap,
            EvidenceProvenanceId::from_text("projection/closed-wasm-provenance-v1")
                .map_err(|error| QualificationError::Checker(error.to_string()))?,
            EvidenceSetId::from_text("projection/closed-wasm-support-v1")
                .map_err(|error| QualificationError::Checker(error.to_string()))?,
        )
        .map_err(|error| QualificationError::CheckerUnavailable(error.to_string()))?;
    Ok((checker_owner, authority, receipt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection::{DeclaredInputSelector, ExecutionSemantics, ProjectionBudget};

    const EMPTY_MODULE: &[u8] = &[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

    fn policy() -> ProjectorPolicy {
        ProjectorPolicy {
            input_shape: Datum::String("input".to_owned()).content_id().unwrap(),
            reads: DeclaredInputSelector::new([]),
            imports: DeterministicImportManifest::default(),
            execution: ExecutionSemantics {
                id: "projection/wasm-v1".to_owned(),
                canonical_nan: true,
                canonical_collections: true,
                fresh_instance: true,
            },
            budgets: ProjectionBudget {
                max_inputs: 4,
                max_output_bytes: 1024,
                max_fuel: 10,
                max_memory_bytes: 4096,
            },
            requires_confinement: false,
        }
    }

    fn module_with_start(index: u8) -> Vec<u8> {
        let mut bytes = EMPTY_MODULE.to_vec();
        bytes.extend_from_slice(&[0x08, 0x01, index]);
        bytes
    }

    #[test]
    fn parsed_start_is_part_of_the_receipt_subject() {
        let policy = policy();
        let module = module_with_start(7);
        let admission = ClosedWasmAdmission::issue(&module, &policy).unwrap();
        assert_eq!(admission.evidence.start, Some(7));
        assert!(admission.qualify(&policy).unwrap().is_closed_wasm());
        let mut forged = admission.evidence.clone();
        forged.start = None;
        assert_eq!(
            ProjectorQualificationVerifier::closed_wasm(&policy, &forged, &admission.authority)
                .unwrap_err(),
            QualificationError::WrongCheckerSubject
        );
    }

    #[test]
    fn a_forged_module_identity_is_the_wrong_subject() {
        let policy = policy();
        let admission = ClosedWasmAdmission::issue(EMPTY_MODULE, &policy).unwrap();
        let mut forged = admission.evidence.clone();
        forged.module = Datum::Bytes(b"other-module".to_vec()).content_id().unwrap();
        assert_eq!(
            ProjectorQualificationVerifier::closed_wasm(&policy, &forged, &admission.authority)
                .unwrap_err(),
            QualificationError::WrongCheckerSubject
        );
    }

    #[test]
    fn a_caller_runtime_is_not_the_measured_adapter() {
        let policy = policy();
        let admission = ClosedWasmAdmission::issue(EMPTY_MODULE, &policy).unwrap();
        let measured = measured_runtime().unwrap();
        assert_eq!(admission.evidence.runtime, measured);
        assert!(!measured.semantics.canonical_nan);
        assert!(measured.semantics.canonical_collections);
        assert!(!measured.semantics.fresh_instance);
        let mut forged_nan = admission.evidence.clone();
        forged_nan.runtime.semantics.canonical_nan = true;
        assert_eq!(
            ProjectorQualificationVerifier::closed_wasm(&policy, &forged_nan, &admission.authority)
                .unwrap_err(),
            QualificationError::RuntimeSemanticsUnqualified
        );
        let mut forged_code = admission.evidence.clone();
        forged_code.runtime.code = Datum::String("caller-runtime".to_owned())
            .content_id()
            .unwrap();
        assert_eq!(
            ProjectorQualificationVerifier::closed_wasm(
                &policy,
                &forged_code,
                &admission.authority
            )
            .unwrap_err(),
            QualificationError::RuntimeSemanticsUnqualified
        );
    }
}
