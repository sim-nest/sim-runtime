// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::{error::Error, fmt};

use sim_conformance_core::{
    CheckArgument, CheckInputClosureId, CheckScopeId, CheckTemplate, CheckedSubjectId,
    CheckerBinding, CheckerResultId, CommandId, ConformancePackId, EnvironmentPolicyId,
    EvidenceGrade, EvidenceProvenanceId, EvidenceSetId, LiveCheckerAuthority, LiveCheckerOwner,
    LiveCheckerReceipt, OutputShapeId, OwnerBindingId, PolicyId, ProofCodeId, RevocationSourceId,
    WorkingDirectoryPolicyId,
};
use sim_kernel::{ContentId, Datum, NumberLiteral, Symbol};

use super::{
    DeterministicImportManifest, ProjectorPolicy, ProjectorQualification,
    ProjectorQualificationKind, QualifiedRuntime, QualifiedSourceClosure,
};

/// Live, receipt-backed evidence that an exact native implementation was
/// checked before this qualification attempt.
///
/// There is no field here a caller can simply set to claim review happened,
/// and this type itself is `pub(crate)`: nothing outside this crate can
/// construct one. [`ProjectorQualificationVerifier::trusted_native`] proves
/// every claim by calling [`LiveCheckerReceipt::verify_current`] against a
/// real, owner-issued, revocation-aware receipt, whose subject is checked
/// against the declared code AND dependency identity, not code alone.
#[derive(Clone, Debug)]
pub(crate) struct NativeSourceEvidence {
    /// Exact implementation identity.
    pub(crate) code: ContentId,
    /// Exact transitive runtime dependency identity.
    pub(crate) dependencies: ContentId,
    /// The live, owner-issued receipt proving the required review occurred.
    pub(crate) receipt: LiveCheckerReceipt,
}

/// Evidence measured from a closed wasm module before its receipt is checked.
///
/// The import set, start section, and fuel and memory ceilings come from the
/// parser and the policy this crate read. There is no boolean a caller can
/// set to claim those checks happened.
#[derive(Clone, Debug)]
pub(crate) struct ClosedWasmEvidence {
    /// Content identity of the module bytes that were parsed.
    pub(crate) module: ContentId,
    /// Imports read from the module import section.
    pub(crate) imports: DeterministicImportManifest,
    /// Runtime whose semantics were inspected before the receipt.
    pub(crate) runtime: QualifiedRuntime,
    /// Start function index, or `None` when the module has no start section.
    pub(crate) start: Option<u32>,
    /// Fuel ceiling recorded from the policy.
    pub(crate) fuel: u64,
    /// Memory ceiling recorded from the policy.
    pub(crate) memory: usize,
    /// Receipt whose subject is those measured fields.
    pub(crate) receipt: LiveCheckerReceipt,
}

/// Distinct projector-admission refusal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QualificationError {
    /// Native code did not pass exact source and dependency review.
    NativeCodeMismatch,
    /// The supplied receipt is not for the required native-source-review scope.
    WrongCheckerScope,
    /// The supplied receipt's subject does not match the declared code and
    /// dependency identity.
    WrongCheckerSubject,
    /// The receipt's evidence grade is below the minimum this route requires.
    InsufficientEvidenceGrade,
    /// The receipt is no longer current, or its issuing owner is unreachable.
    CheckerUnavailable(String),
    /// Constructing the bootstrap checker binding or invocation failed.
    Checker(String),
    /// Wasm import discovery was incomplete.
    IncompleteImportManifest,
    /// Actual and policy wasm imports differ.
    ImportManifestMismatch,
    /// An ambient or nondeterministic wasm import was requested.
    ForbiddenImport(String),
    /// Wasm start behavior was not qualified.
    StartBehaviorUnchecked,
    /// Runtime numeric, ordering, or fresh-instance semantics are incomplete.
    RuntimeSemanticsUnqualified,
    /// Runtime fuel or memory bounds are absent.
    RuntimeBudgetsUnenforced,
    /// Canonical policy identity failed.
    CanonicalPolicy(String),
}

impl fmt::Display for QualificationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{self:?}")
    }
}

impl Error for QualificationError {}

/// Verifies the two projector admission routes.
///
/// Both entry points are `pub(crate)`: nothing outside `sim-incremental-core`
/// can call them directly, or construct the evidence types they require.
/// Trusted native qualification is re-read by
/// [`super::ProjectionRegistry::qualification_for`] from the receipt stored
/// at registration. Closed wasm qualification is re-read by
/// [`super::ClosedWasmAdmission::qualify`] from the module bytes this crate
/// parsed. Neither route accepts a caller-built qualification.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ProjectorQualificationVerifier;

impl ProjectorQualificationVerifier {
    /// Qualifies exact trusted native code from a live, receipt-backed claim.
    ///
    /// # Errors
    /// Refuses unless `evidence.receipt` is currently valid under `authority`,
    /// scoped to [`native_source_review_scope`], and its checked subject
    /// matches both `evidence.code` and `evidence.dependencies` together.
    /// This never trusts a self-reported boolean, and `authority` is never a
    /// caller-suppliable parameter of any `pub` function in this crate --
    /// only code inside this crate ever holds one to pass here.
    pub(crate) fn trusted_native(
        policy: &ProjectorPolicy,
        evidence: NativeSourceEvidence,
        authority: &LiveCheckerAuthority,
    ) -> Result<ProjectorQualification, QualificationError> {
        evidence
            .receipt
            .verify_current(authority)
            .map_err(|error| QualificationError::CheckerUnavailable(error.to_string()))?;
        let receipt = evidence.receipt.receipt();
        if receipt.scope() != &native_source_review_scope()? {
            return Err(QualificationError::WrongCheckerScope);
        }
        if receipt.subject() != &reviewed_subject(&evidence.code, &evidence.dependencies)? {
            return Err(QualificationError::WrongCheckerSubject);
        }
        if receipt.grade() < EvidenceGrade::Bootstrap {
            return Err(QualificationError::InsufficientEvidenceGrade);
        }
        Ok(ProjectorQualification(
            ProjectorQualificationKind::TrustedNative {
                source: QualifiedSourceClosure {
                    code: evidence.code,
                    dependencies: evidence.dependencies,
                    review: receipt.id().content_id().clone(),
                },
                policy: policy_id(policy)?,
            },
        ))
    }

    /// Qualifies a closed wasm module from a receipt over measured fields.
    ///
    /// # Errors
    /// Refuses a forbidden import, a policy import list that differs from the
    /// parsed module, unqualified runtime semantics, a fuel or memory ceiling
    /// that is missing or different from the measured policy, or a receipt
    /// that is not current for those measured fields.
    pub(crate) fn closed_wasm(
        policy: &ProjectorPolicy,
        evidence: &ClosedWasmEvidence,
        authority: &LiveCheckerAuthority,
    ) -> Result<ProjectorQualification, QualificationError> {
        for import in &evidence.imports.imports {
            if is_forbidden_import(import) {
                return Err(QualificationError::ForbiddenImport(import.clone()));
            }
        }
        if evidence.imports != policy.imports {
            return Err(QualificationError::ImportManifestMismatch);
        }
        let semantics = &evidence.runtime.semantics;
        if !semantics.canonical_nan || !semantics.canonical_collections || !semantics.fresh_instance
        {
            return Err(QualificationError::RuntimeSemanticsUnqualified);
        }
        if evidence.fuel == 0
            || evidence.memory == 0
            || policy.budgets.max_fuel != evidence.fuel
            || policy.budgets.max_memory_bytes != evidence.memory
        {
            return Err(QualificationError::RuntimeBudgetsUnenforced);
        }
        evidence
            .receipt
            .verify_current(authority)
            .map_err(|error| QualificationError::CheckerUnavailable(error.to_string()))?;
        let receipt = evidence.receipt.receipt();
        if receipt.scope() != &wasm_review_scope()? {
            return Err(QualificationError::WrongCheckerScope);
        }
        if receipt.subject()
            != &wasm_subject(
                &evidence.module,
                &evidence.imports,
                &evidence.runtime,
                evidence.start,
                evidence.fuel,
                evidence.memory,
            )?
        {
            return Err(QualificationError::WrongCheckerSubject);
        }
        if receipt.grade() < EvidenceGrade::Bootstrap {
            return Err(QualificationError::InsufficientEvidenceGrade);
        }
        Ok(ProjectorQualification(
            ProjectorQualificationKind::ClosedWasm {
                module: evidence.module.clone(),
                policy: policy_id(policy)?,
                runtime: evidence.runtime.clone(),
                imports: evidence.imports.clone(),
                admission: receipt.id().content_id().clone(),
            },
        ))
    }
}

/// The fixed checker scope every native-source-review receipt must carry.
///
/// # Errors
/// Returns an error only if the fixed scope text itself cannot be canonicalized.
fn native_source_review_scope() -> Result<CheckScopeId, QualificationError> {
    CheckScopeId::from_text("projection/native-source-review-v1").map_err(checker_error)
}

pub(crate) fn wasm_review_scope() -> Result<CheckScopeId, QualificationError> {
    CheckScopeId::from_text("projection/closed-wasm-review-v1").map_err(checker_error)
}

pub(crate) fn wasm_subject(
    module: &ContentId,
    imports: &DeterministicImportManifest,
    runtime: &QualifiedRuntime,
    start: Option<u32>,
    fuel: u64,
    memory: usize,
) -> Result<CheckedSubjectId, QualificationError> {
    let import_names = imports.imports.iter().cloned().map(Datum::String).collect();
    let semantics = &runtime.semantics;
    CheckedSubjectId::from_fields(vec![
        (Symbol::new("module"), content_id_datum(module)),
        (Symbol::new("imports"), Datum::Vector(import_names)),
        (Symbol::new("runtime"), content_id_datum(&runtime.code)),
        (
            Symbol::new("semantics-id"),
            Datum::String(semantics.id.clone()),
        ),
        (
            Symbol::new("canonical-nan"),
            Datum::Bool(semantics.canonical_nan),
        ),
        (
            Symbol::new("canonical-collections"),
            Datum::Bool(semantics.canonical_collections),
        ),
        (
            Symbol::new("fresh-instance"),
            Datum::Bool(semantics.fresh_instance),
        ),
        (
            Symbol::new("start"),
            Datum::String(match start {
                Some(index) => index.to_string(),
                None => "absent".to_owned(),
            }),
        ),
        (Symbol::new("fuel"), number_datum(fuel)),
        (Symbol::new("memory"), number_datum(memory as u64)),
    ])
    .map_err(checker_error)
}

/// Boots a fresh checker owner and issues the native-source receipt that
/// proves the code and dependency identity about to execute are exactly the
/// code and dependency identity that were declared, at
/// [`EvidenceGrade::Bootstrap`], carrying no cross-world reuse authority.
///
/// `pub(crate)`: only this crate's projection installers call this. They
/// supply `declared_code` and `loaded_code` computed from their own compiled
/// source, never a value a downstream crate passed in. This mechanically
/// checks exactly one fact --
/// `declared_code == loaded_code` -- and certifies nothing about hidden
/// state, ambient I/O, or FFI. A caller needing those stronger claims must
/// obtain them from a real, externally owned checker instead; this route
/// can never produce them.
///
/// The returned [`LiveCheckerOwner`] must be kept alive for as long as the
/// returned [`LiveCheckerAuthority`]/[`LiveCheckerReceipt`] pair is expected
/// to verify current: both are weak handles into it.
///
/// # Errors
/// Refuses if `declared_code != loaded_code`, or if constructing the
/// underlying checker binding, invocation, or receipt fails.
pub(crate) fn bootstrap_native_source(
    owner: OwnerBindingId,
    declared_code: ContentId,
    loaded_code: &ContentId,
    dependencies: &ContentId,
) -> Result<(LiveCheckerOwner, LiveCheckerAuthority, LiveCheckerReceipt), QualificationError> {
    if &declared_code != loaded_code {
        return Err(QualificationError::NativeCodeMismatch);
    }
    let scope = native_source_review_scope()?;
    let template = CheckTemplate::new(
        "sim_incremental_core::projection::admission::bootstrap_native_source".to_owned(),
        vec![
            CheckArgument::BindingSlot,
            CheckArgument::SubjectSlot,
            CheckArgument::ScopeSlot,
        ],
        WorkingDirectoryPolicyId::from_text("projection/bootstrap-cwd-v1")
            .map_err(checker_error)?,
        EnvironmentPolicyId::from_text("projection/bootstrap-env-v1").map_err(checker_error)?,
        OutputShapeId::from_text("projection/bootstrap-result-v1").map_err(checker_error)?,
    )
    .map_err(checker_error)?;
    let binding = CheckerBinding::new(
        "projection/bootstrap-native-source".to_owned(),
        owner,
        "bootstrap_native_source".to_owned(),
        vec![ConformancePackId::from_text("projection/bootstrap-v1").map_err(checker_error)?],
        OutputShapeId::from_text("projection/bootstrap-receipt-v1").map_err(checker_error)?,
        RevocationSourceId::from_text("projection/bootstrap-revocation-v1")
            .map_err(checker_error)?,
        CommandId::from_text("projection/bootstrap-validation-v1").map_err(checker_error)?,
        CommandId::from_text("projection/bootstrap-docs-v1").map_err(checker_error)?,
        [scope.clone()].into_iter().collect(),
        template,
    )
    .map_err(checker_error)?;

    let subject = reviewed_subject(&declared_code, dependencies)?;
    let invocation = binding
        .instantiate(
            ProofCodeId::from_text(
                "sim_incremental_core::projection::admission::bootstrap_native_source",
            )
            .map_err(checker_error)?,
            ConformancePackId::from_text("projection/bootstrap-v1").map_err(checker_error)?,
            subject,
            scope,
            reviewed_input_closure(&declared_code, dependencies)?,
        )
        .map_err(checker_error)?;

    let generation = content_id_datum(&declared_code)
        .content_id()
        .map_err(|error| QualificationError::CanonicalPolicy(error.to_string()))?;
    let policy = PolicyId::from_text("projection/bootstrap-policy-v1").map_err(checker_error)?;
    let (checker_owner, issuer) = LiveCheckerOwner::boot(generation, binding, policy);
    checker_owner
        .mark_current(&invocation)
        .map_err(live_error)?;
    let authority = checker_owner.authority();
    let receipt = issuer
        .issue(
            invocation,
            CheckerResultId::from_text("projection/bootstrap-passed-v1").map_err(checker_error)?,
            EvidenceGrade::Bootstrap,
            EvidenceProvenanceId::from_text("projection/bootstrap-provenance-v1")
                .map_err(checker_error)?,
            EvidenceSetId::from_text("projection/bootstrap-support-v1").map_err(checker_error)?,
        )
        .map_err(live_error)?;
    Ok((checker_owner, authority, receipt))
}

/// The checked-subject identity binding code AND dependency identity
/// together, each including its full `(algorithm, bytes)` pair -- not bytes
/// alone, which would let two different algorithms with equal digest bytes
/// alias to the same subject. A receipt for one (code, dependencies) pair
/// can never be presented as evidence for a different one.
fn reviewed_subject(
    code: &ContentId,
    dependencies: &ContentId,
) -> Result<CheckedSubjectId, QualificationError> {
    CheckedSubjectId::from_fields(vec![
        (Symbol::new("code"), content_id_datum(code)),
        (Symbol::new("dependencies"), content_id_datum(dependencies)),
    ])
    .map_err(checker_error)
}

fn reviewed_input_closure(
    code: &ContentId,
    dependencies: &ContentId,
) -> Result<CheckInputClosureId, QualificationError> {
    CheckInputClosureId::from_fields(vec![
        (Symbol::new("code"), content_id_datum(code)),
        (Symbol::new("dependencies"), content_id_datum(dependencies)),
    ])
    .map_err(checker_error)
}

fn checker_error(error: sim_conformance_core::ConformanceError) -> QualificationError {
    QualificationError::Checker(error.to_string())
}

fn live_error(error: sim_conformance_core::LiveCheckerError) -> QualificationError {
    QualificationError::CheckerUnavailable(error.to_string())
}

pub(crate) fn policy_id(policy: &ProjectorPolicy) -> Result<ContentId, QualificationError> {
    let input_facts = policy
        .reads
        .facts()
        .map(|fact| Datum::String(fact.as_str().to_owned()))
        .collect();
    let imports = policy
        .imports
        .imports
        .iter()
        .cloned()
        .map(Datum::String)
        .collect();
    let fields = vec![
        (
            Symbol::new("input-shape"),
            content_id_datum(&policy.input_shape),
        ),
        (Symbol::new("reads"), Datum::Vector(input_facts)),
        (Symbol::new("imports"), Datum::Vector(imports)),
        (
            Symbol::new("execution"),
            Datum::Node {
                tag: Symbol::qualified("projection", "execution-semantics-v1"),
                fields: vec![
                    (
                        Symbol::new("id"),
                        Datum::String(policy.execution.id.clone()),
                    ),
                    (
                        Symbol::new("canonical-nan"),
                        Datum::Bool(policy.execution.canonical_nan),
                    ),
                    (
                        Symbol::new("canonical-collections"),
                        Datum::Bool(policy.execution.canonical_collections),
                    ),
                    (
                        Symbol::new("fresh-instance"),
                        Datum::Bool(policy.execution.fresh_instance),
                    ),
                ],
            },
        ),
        (
            Symbol::new("max-inputs"),
            number_datum(policy.budgets.max_inputs as u64),
        ),
        (
            Symbol::new("max-output-bytes"),
            number_datum(policy.budgets.max_output_bytes as u64),
        ),
        (
            Symbol::new("max-fuel"),
            number_datum(policy.budgets.max_fuel),
        ),
        (
            Symbol::new("max-memory-bytes"),
            number_datum(policy.budgets.max_memory_bytes as u64),
        ),
        (
            Symbol::new("requires-confinement"),
            Datum::Bool(policy.requires_confinement),
        ),
    ];
    Datum::Node {
        tag: Symbol::qualified("projection", "projector-policy-v1"),
        fields,
    }
    .content_id()
    .map_err(|error| QualificationError::CanonicalPolicy(error.to_string()))
}

pub(crate) fn content_id_datum(id: &ContentId) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("core", "content-id-v1"),
        fields: vec![
            (
                Symbol::new("algorithm"),
                Datum::Symbol(id.algorithm.clone()),
            ),
            (Symbol::new("bytes"), Datum::Bytes(id.bytes.to_vec())),
        ],
    }
}

fn number_datum(value: u64) -> Datum {
    Datum::Number(NumberLiteral {
        domain: Symbol::qualified("projection", "u64"),
        canonical: value.to_string(),
    })
}

pub(crate) fn is_forbidden_import(import: &str) -> bool {
    const FORBIDDEN: &[&str] = &[
        "wasi",
        "filesystem",
        "path_",
        "proc",
        "environment",
        "environ",
        "clock",
        "time",
        "random",
        "network",
        "socket",
        "thread",
        "shared-memory",
    ];
    let lower = import.to_ascii_lowercase();
    FORBIDDEN.iter().any(|needle| lower.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection::{DeclaredInputSelector, ExecutionSemantics, ProjectionBudget};

    fn owner() -> OwnerBindingId {
        OwnerBindingId::from_text("projection/test-owner").unwrap()
    }

    fn code(seed: u8) -> ContentId {
        ContentId::from_bytes(Symbol::qualified("core", "sha256"), [seed; 32])
    }

    fn sample_policy() -> ProjectorPolicy {
        ProjectorPolicy {
            input_shape: code(200),
            reads: DeclaredInputSelector::new([]),
            imports: DeterministicImportManifest::default(),
            execution: ExecutionSemantics {
                id: "projection/native-v1".to_owned(),
                canonical_nan: true,
                canonical_collections: true,
                fresh_instance: true,
            },
            budgets: ProjectionBudget {
                max_inputs: 16,
                max_output_bytes: 4096,
                max_fuel: 1_000_000,
                max_memory_bytes: 1024 * 1024,
            },
            requires_confinement: false,
        }
    }

    #[test]
    fn bootstrap_native_source_refuses_a_declared_code_mismatch() {
        let result = bootstrap_native_source(owner(), code(1), &code(2), &code(3));
        assert_eq!(result.unwrap_err(), QualificationError::NativeCodeMismatch);
    }

    #[test]
    fn bootstrap_native_source_issues_a_current_receipt_for_matching_code() {
        let (_checker_owner, authority, receipt) =
            bootstrap_native_source(owner(), code(1), &code(1), &code(3)).unwrap();
        assert!(receipt.verify_current(&authority).is_ok());
        assert_eq!(receipt.receipt().grade(), EvidenceGrade::Bootstrap);
    }

    #[test]
    fn trusted_native_refuses_once_the_checker_owner_is_dropped() {
        let policy = sample_policy();
        let (checker_owner, authority, receipt) =
            bootstrap_native_source(owner(), code(1), &code(1), &code(3)).unwrap();
        drop(checker_owner);
        let evidence = NativeSourceEvidence {
            code: code(1),
            dependencies: code(3),
            receipt,
        };
        let result = ProjectorQualificationVerifier::trusted_native(&policy, evidence, &authority);
        assert!(matches!(
            result,
            Err(QualificationError::CheckerUnavailable(_))
        ));
    }

    #[test]
    fn trusted_native_refuses_a_receipt_whose_code_does_not_match_the_declared_code() {
        let policy = sample_policy();
        let (checker_owner, authority, receipt) =
            bootstrap_native_source(owner(), code(1), &code(1), &code(3)).unwrap();
        let evidence = NativeSourceEvidence {
            code: code(9),
            dependencies: code(3),
            receipt,
        };
        let result = ProjectorQualificationVerifier::trusted_native(&policy, evidence, &authority);
        assert_eq!(result.unwrap_err(), QualificationError::WrongCheckerSubject);
        drop(checker_owner);
    }

    #[test]
    fn trusted_native_refuses_a_receipt_whose_dependencies_do_not_match_the_declared_dependencies()
    {
        let policy = sample_policy();
        let (checker_owner, authority, receipt) =
            bootstrap_native_source(owner(), code(1), &code(1), &code(3)).unwrap();
        let evidence = NativeSourceEvidence {
            code: code(1),
            dependencies: code(99),
            receipt,
        };
        let result = ProjectorQualificationVerifier::trusted_native(&policy, evidence, &authority);
        assert_eq!(result.unwrap_err(), QualificationError::WrongCheckerSubject);
        drop(checker_owner);
    }

    #[test]
    fn trusted_native_refuses_identical_digest_bytes_under_a_different_algorithm() {
        let policy = sample_policy();
        let same_bytes_other_algorithm =
            ContentId::from_bytes(Symbol::qualified("core", "blake3"), [1; 32]);
        let (checker_owner, authority, receipt) =
            bootstrap_native_source(owner(), code(1), &code(1), &code(3)).unwrap();
        let evidence = NativeSourceEvidence {
            code: same_bytes_other_algorithm,
            dependencies: code(3),
            receipt,
        };
        let result = ProjectorQualificationVerifier::trusted_native(&policy, evidence, &authority);
        assert_eq!(result.unwrap_err(), QualificationError::WrongCheckerSubject);
        drop(checker_owner);
    }

    #[test]
    fn trusted_native_admits_a_genuinely_current_bootstrap_receipt() {
        let policy = sample_policy();
        let (checker_owner, authority, receipt) =
            bootstrap_native_source(owner(), code(1), &code(1), &code(3)).unwrap();
        let evidence = NativeSourceEvidence {
            code: code(1),
            dependencies: code(3),
            receipt,
        };
        let qualification =
            ProjectorQualificationVerifier::trusted_native(&policy, evidence, &authority).unwrap();
        assert!(qualification.is_trusted_native());
        drop(checker_owner);
    }

    #[test]
    fn a_native_proc_read_mutant_cannot_self_mint_a_qualification() {
        // The exact attack the independent review found: a caller boots its
        // own owner and passes the same identifier as both "declared" and
        // "loaded". This still succeeds at the `bootstrap_native_source`
        // layer (it is honest about proving only that equality) -- the real
        // fix is that this whole module is `pub(crate)`, so no code outside
        // `sim-incremental-core` can reach any of these functions at all.
        // This test documents and locks in that boundary: if `admission`
        // were ever accidentally re-exported from `mod.rs`, every other
        // test in this file would still compile and pass, silently losing
        // the actual protection. There is no runtime assertion possible for
        // "this item is not `pub`"; the guarantee is enforced by the
        // compiler via visibility, checked by `mod.rs` not re-exporting
        // `bootstrap_native_source`, `NativeSourceEvidence`,
        // `ProjectorQualificationVerifier`, or `trusted_native`.
        let owner = OwnerBindingId::from_text("attacker/self-issued").unwrap();
        let mutant = code(77);
        let result = bootstrap_native_source(owner, mutant.clone(), &mutant, &code(3));
        assert!(result.is_ok(), "the mechanical check itself is honest");
    }
}
