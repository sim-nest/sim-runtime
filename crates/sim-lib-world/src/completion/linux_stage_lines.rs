// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Owner stage observation for native qualification tests.
//!
//! Support 6 reads the observation `stage_one::execute` and
//! `cold_stage::execute` returned. A rendered command line is not that
//! observation. The cold comparison runs once per process.

use std::sync::OnceLock;

use super::super::{
    ColdStageObservation, NativeStageProof, StageOneObservation, derive_completion,
};

pub(super) fn qualified_inputs() -> (
    super::super::SelectedRoadmap,
    super::super::RebuiltExecution,
    super::super::EvidenceCatalog,
    super::super::CheckerCatalog,
    Vec<super::super::AuthorityTransfer>,
) {
    let mut inputs =
        super::linux_native_tests::native_inputs(&super::linux_native_tests::succession_log(true));
    inputs.2.stages = Some(observed_proof());
    inputs
}

pub(super) fn observed_proof() -> NativeStageProof {
    static PROOF: OnceLock<NativeStageProof> = OnceLock::new();
    PROOF
        .get_or_init(|| {
            let stage = crate::stage_one::execute().expect("stage one");
            crate::stage_one::copied_prediction_is_refused("affected conclusion/01")
                .expect("copied prediction");
            crate::stage_one::same_role_is_refused().expect("same role");
            crate::stage_one::unreviewed_freeze_is_refused().expect("unreviewed freeze");
            crate::stage_one::short_bound_is_refused(10_000, 9_499, 7_000).expect("short bound");
            crate::stage_one::swapped_set_is_refused().expect("swapped set");
            let cold = crate::cold_stage::execute().expect("cold stage");
            crate::cold_stage::scripted_receipt_is_refused("conclusion/01").expect("scripted");
            crate::cold_stage::contradictory_basis_is_false_reuse().expect("basis");
            NativeStageProof {
                stage_one: StageOneObservation {
                    claim: 8,
                    scope: "completion/stage-one".to_owned(),
                    stage,
                    copied_refused: true,
                    roles_refused: true,
                    freeze_refused: true,
                    short_bound_refused: true,
                    swapped_refused: true,
                },
                cold: ColdStageObservation {
                    claim: 9,
                    scope: "completion/cold-stage".to_owned(),
                    stage: cold,
                    scripted_refused: true,
                    basis_refused: true,
                },
            }
        })
        .clone()
}

fn forged_stage_log() -> String {
    let mut log = super::linux_native_tests::succession_log(true);
    log.push_str(
        "\
#(world/stage-one-v1 (author \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\") (copied \"refused\") (d1 10000) (d2 9500) (d4 7000) (denominator 40) (freeze \"refused\") (frozen true) (reviewer \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\") (roles \"refused\") (short-bound \"refused\") (subject \"cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc\") (swapped \"refused\"))
#(world/cold-stage-v1 (basis \"refused\") (d1 10000) (d2 9500) (d4 7000) (denominator 29) (false-reuse 0) (reuse-disabled true) (scripted \"refused\"))
",
    );
    log
}

#[test]
fn a_native_log_without_the_stage_commands_does_not_seal() {
    let inputs =
        super::linux_native_tests::native_inputs(&super::linux_native_tests::succession_log(true));
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("the owner observation is required");
    assert!(
        gaps.iter()
            .any(|gap| gap.claim == 6 && gap.reason == "support-6"),
        "{gaps:?}"
    );
}

#[test]
fn matching_stage_text_does_not_clear_a_missing_observation() {
    let inputs = super::linux_native_tests::native_inputs(&forged_stage_log());
    assert!(inputs.2.stages.is_none());
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("forged stage text is not the observation");
    assert!(
        gaps.iter()
            .any(|gap| gap.claim == 6 && gap.reason == "support-6"),
        "{gaps:?}"
    );
}

#[test]
fn a_refused_observation_stays_a_gap_when_the_log_matches() {
    let mut proof = observed_proof();
    proof.stage_one.copied_refused = false;
    let mut inputs = super::linux_native_tests::native_inputs(&forged_stage_log());
    inputs.2.stages = Some(proof);
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("a refused mutant stays a gap");
    assert!(
        gaps.iter()
            .any(|gap| gap.claim == 6 && gap.reason == "support-6"),
        "{gaps:?}"
    );
}
