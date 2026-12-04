// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Durable semantic projections over sealed, caller-supplied world facts.
//!
//! Projection is deliberately separate from observation and execution. A
//! provider receives an immutable selected view, has no I/O port, and returns a
//! canonical value plus the exact facts it consumed. Admission proves which
//! implementation and input policy may produce reusable results; confinement
//! records effect bounds independently.

mod admission;
mod assay;
mod assay_repair;
mod builtin;
mod engine;
mod graph;
mod model;
mod wasm_module;

// NativeSourceEvidence, ProjectorQualificationVerifier, and
// bootstrap_native_source are `pub(crate)`, deliberately not re-exported: no
// downstream crate can construct native evidence, call the native verifier,
// or mint a bootstrap receipt. Trusted native qualification is re-read by
// `ProjectionRegistry::qualification_for`. Closed wasm qualification is
// re-read by `ClosedWasmAdmission::qualify` from the module bytes that
// admission parsed.
pub use admission::QualificationError;
#[cfg(test)]
use admission::bootstrap_native_source;
pub use assay::{
    AssayContract, AssayError, AssayOutcome, ControlledDelta, ControlledDeltaClass,
    ExpectedClosure, ExpectedClosureSet, ExpectedClosureViolation, PredictedClosureAssay,
    PredictedClosureReport, PredictedWork, StageOneQualification,
};
pub use assay_repair::{
    ArchitectureFaultReview, ProjectionRepairItem, ProjectionRepairSet, ProjectionRepairTracker,
    RepairDisposition,
};
pub use builtin::{
    BASELINE_PROJECTION_KINDS, PathSelectionRules, SEMANTIC_TEXT_KIND, SelectFactsProvider,
    install_baseline_providers, install_semantic_text_provider,
};
pub use engine::{ConfigShapeVerifier, ProjectionEngine, ProjectionRegistry};
pub use graph::{ClosureError, FederatedClosure, OwnerProjectionGraph};
pub use model::{
    ConclusionId, ConfinementEvidence, DeclaredInputSelector, DeterministicImportManifest,
    ExecutionSemantics, Explanation, FactId, MediatedAccessWitness, ObservedFact, ObservedWorld,
    PackageIdentity, ProjectionBudget, ProjectionDigest, ProjectionError, ProjectionInputs,
    ProjectionKindRef, ProjectionOutput, ProjectionProvider, ProjectionResult, ProjectionSpec,
    ProjectorPolicy, ProjectorQualification, QualifiedRuntime, QualifiedSourceClosure,
};
pub use wasm_module::ClosedWasmAdmission;
// ProjectorQualificationKind is `pub(crate)`: only this crate's own admission
// logic constructs a ProjectorQualification's contents. Not re-exported.
use model::ProjectorQualificationKind;

#[cfg(test)]
mod assay_tests;
#[cfg(test)]
mod tests;
