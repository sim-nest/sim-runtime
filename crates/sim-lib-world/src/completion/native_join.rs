// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Production join of one stage observation and one native cleanup hold.
//!
//! `derive_completion` stays pure. This function attaches the stage
//! observation and the cleanup trace, then calls that owner. The cleanup
//! clock is the selected operation exclusive flock, including its sync.

use std::time::Duration;

use super::{
    AuthorityTransfer, CheckerCatalog, ColdStageObservation, CompletionGap, CompletionSeal,
    EvidenceCatalog, NativeCleanup, NativeStageProof, RebuiltExecution, SelectedRoadmap,
    StageOneObservation, derive_completion,
};
use crate::WorldError;

/// Attaches `stages` and a live cleanup hold for the evidence subject, then derives.
///
/// A missing `stages` asks the stage owners to issue evidence for that
/// subject. `pause` is silence after the in-hold sync and before release.
/// The returned gaps or seal are the completion owner result. This path
/// measures the flock now. A commitment that is already kept stays in
/// place, and that retained trace is credited after this healthy hold.
/// `complete_retained` does not measure.
pub fn complete_native(
    selected: &SelectedRoadmap,
    state: &RebuiltExecution,
    evidence: &EvidenceCatalog,
    checks: &CheckerCatalog,
    transfers: &[AuthorityTransfer],
    stages: Option<&NativeStageProof>,
    pause: Duration,
) -> Result<CompletionSeal, Vec<CompletionGap>> {
    let issued = issued_stages(evidence, stages)?;
    let occurrence = evidence.final_world.value.clone();
    let cleanup = attached_cleanup(&occurrence, pause);
    derive_owned(
        selected, state, evidence, checks, transfers, issued, cleanup,
    )
}

/// Derives from the cleanup record already on `evidence`.
///
/// The caller reopened that record by occurrence. This path does not take
/// a flock and does not replace an absent record with a live hold.
pub(crate) fn complete_retained(
    selected: &SelectedRoadmap,
    state: &RebuiltExecution,
    evidence: &EvidenceCatalog,
    checks: &CheckerCatalog,
) -> Result<CompletionSeal, Vec<CompletionGap>> {
    check_stage_line(evidence)?;
    let transfers = crate::stage_one::installed_transfer::recorded(
        &evidence.final_world.value,
        !state.artifacts.is_empty(),
        evidence.stages.as_ref(),
    );
    derive_completion(selected, state, evidence, checks, &transfers)
}

fn check_stage_line(evidence: &EvidenceCatalog) -> Result<(), Vec<CompletionGap>> {
    let occurrence = &evidence.final_world.value;
    if let Some(line) = &evidence.stage_evidence {
        let recorded = crate::stage_one::owner_recorded(occurrence);
        if !recorded || !crate::stage_evidence::admitted_for(line, occurrence) {
            return Err(vec![CompletionGap {
                claim: 8,
                reason: "support-missing".to_owned(),
            }]);
        }
    }
    Ok(())
}

fn issued_stages(
    evidence: &EvidenceCatalog,
    stages: Option<&NativeStageProof>,
) -> Result<Option<NativeStageProof>, Vec<CompletionGap>> {
    check_stage_line(evidence)?;
    let occurrence = &evidence.final_world.value;
    let issued = match stages {
        Some(proof) => Some(proof.clone()),
        // The admitted stage line is claim 8. It is not the support 6 bond.
        // Issuing a new assay here would hide that open support. The proof
        // is the stage-one and cold-stage commands the owner already ran.
        None if evidence.stage_evidence.is_some() => {
            super::NativeStageProof::recorded_for(occurrence)
        }
        None => issue_for(occurrence).ok(),
    };
    Ok(issued)
}

pub(super) fn attached_cleanup(occurrence: &str, pause: Duration) -> Option<NativeCleanup> {
    match super::native_cleanup::observe_hold(occurrence, pause) {
        Ok(measured) => Some(measured),
        Err(error) if super::native_cleanup::hold_was_kept(&error) => {
            super::native_cleanup::credit_retained(occurrence)
        }
        Err(_) => None,
    }
}

fn derive_owned(
    selected: &SelectedRoadmap,
    state: &RebuiltExecution,
    evidence: &EvidenceCatalog,
    checks: &CheckerCatalog,
    transfers: &[AuthorityTransfer],
    issued: Option<NativeStageProof>,
    cleanup: Option<NativeCleanup>,
) -> Result<CompletionSeal, Vec<CompletionGap>> {
    let mut owned = evidence.clone();
    owned.stages = issued;
    owned.cleanup = cleanup;
    derive_completion(selected, state, &owned, checks, transfers)
}

/// Issues stage-one and cold-stage evidence for `occurrence`.
///
/// # Errors
/// Returns an error when either stage owner or a required refusal fails.
pub(crate) fn issue_for(occurrence: &str) -> Result<NativeStageProof, WorldError> {
    let stage = crate::stage_one::execute_for(occurrence)?;
    let copied_refused = crate::stage_one::copied_prediction_is_refused("affected conclusion/01")?;
    let roles_refused = crate::stage_one::same_role_is_refused()?;
    let freeze_refused = crate::stage_one::unreviewed_freeze_is_refused()?;
    let short_bound_refused = crate::stage_one::short_bound_is_refused(10_000, 9_499, 7_000)?;
    let swapped_refused = crate::stage_one::swapped_set_is_refused()?;
    let cold = crate::cold_stage::execute_for(occurrence)?;
    let scripted_refused = crate::cold_stage::scripted_receipt_is_refused("conclusion/01")?;
    let basis_refused = crate::cold_stage::contradictory_basis_is_false_reuse()?;
    Ok(NativeStageProof {
        stage_one: StageOneObservation {
            claim: 8,
            scope: "completion/stage-one".to_owned(),
            stage,
            copied_refused,
            roles_refused,
            freeze_refused,
            short_bound_refused,
            swapped_refused,
        },
        cold: ColdStageObservation {
            claim: 9,
            scope: "completion/cold-stage".to_owned(),
            stage: cold,
            scripted_refused,
            basis_refused,
        },
    })
}
