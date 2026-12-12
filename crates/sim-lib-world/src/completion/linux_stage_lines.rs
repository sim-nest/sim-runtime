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
            let copied_refused =
                crate::stage_one::copied_prediction_is_refused("affected conclusion/01")
                    .expect("copied prediction");
            let roles_refused = crate::stage_one::same_role_is_refused().expect("same role");
            let freeze_refused =
                crate::stage_one::unreviewed_freeze_is_refused().expect("unreviewed freeze");
            let short_bound_refused =
                crate::stage_one::short_bound_is_refused(10_000, 9_499, 7_000)
                    .expect("short bound");
            let swapped_refused = crate::stage_one::swapped_set_is_refused().expect("swapped set");
            let cold = crate::cold_stage::execute().expect("cold stage");
            let scripted_refused =
                crate::cold_stage::scripted_receipt_is_refused("conclusion/01").expect("scripted");
            let basis_refused =
                crate::cold_stage::contradictory_basis_is_false_reuse().expect("basis");
            NativeStageProof {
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
    proof.stage_one.copied_refused = crate::stage_one::ExecutionBond::invalid();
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

#[test]
fn a_constructed_proof_with_the_same_floors_does_not_seal() {
    let proof = constructed_proof();
    assert!(!proof.stage_one.stage.execution_holds());
    assert!(!proof.stage_one.refusals_hold());
    assert!(!proof.cold.stage.execution_holds());
    assert!(!proof.cold.refusals_hold());
    assert!(super::super::NativeStageProof::parse_token(&proof.digest_token()).is_none());
    let mut inputs = super::linux_native_tests::native_inputs(&forged_stage_log());
    inputs.2.stages = Some(proof);
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("a constructed proof is not the execution");
    assert!(
        gaps.iter()
            .any(|gap| gap.claim == 6 && gap.reason == "support-6"),
        "{gaps:?}"
    );
}

fn constructed_proof() -> NativeStageProof {
    let stage = crate::stage_one::StageOne::rehydrate(
        crate::stage_one::StageDraft {
            subject: hex('a'),
            denominator: 40,
            author: hex('b'),
            reviewer: hex('c'),
            d1: 10_000,
            d2: 9_500,
            d4: 7_000,
            frozen: true,
        },
        &"0".repeat(64),
    )
    .expect("stage draft");
    let cold =
        crate::cold_stage::ColdStage::rehydrate(29, 0, 10_000, 9_500, 7_000, true, &"0".repeat(64))
            .expect("cold draft");
    let bond = crate::stage_one::ExecutionBond::invalid();
    NativeStageProof {
        stage_one: StageOneObservation {
            claim: 8,
            scope: "completion/stage-one".to_owned(),
            stage,
            copied_refused: bond,
            roles_refused: bond,
            freeze_refused: bond,
            short_bound_refused: bond,
            swapped_refused: bond,
        },
        cold: ColdStageObservation {
            claim: 9,
            scope: "completion/cold-stage".to_owned(),
            stage: cold,
            scripted_refused: bond,
            basis_refused: bond,
        },
    }
}

fn hex(byte: char) -> String {
    byte.to_string().repeat(64)
}

#[test]
fn a_copied_stage_digest_does_not_seal() {
    let proof = copied_digest_proof();
    assert!(!proof.stage_one.stage.execution_holds());
    assert!(!proof.stage_one.refusals_hold());
    assert!(!proof.cold.stage.execution_holds());
    assert!(!proof.cold.refusals_hold());
    assert!(super::super::NativeStageProof::parse_token(&proof.digest_token()).is_none());
    let mut inputs = super::linux_native_tests::native_inputs(&forged_stage_log());
    inputs.2.stages = Some(proof);
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("a copied digest is not the execution");
    assert!(
        gaps.iter()
            .any(|gap| gap.claim == 6 && gap.reason == "support-6"),
        "{gaps:?}"
    );
}

fn copied_digest_proof() -> NativeStageProof {
    let subject = hex('a');
    let author = hex('b');
    let reviewer = hex('c');
    let stage_body = format!("stage-one|{subject}|40|{author}|{reviewer}|10000|9500|7000|true");
    let stage = crate::stage_one::StageOne::rehydrate(
        crate::stage_one::StageDraft {
            subject,
            denominator: 40,
            author,
            reviewer,
            d1: 10_000,
            d2: 9_500,
            d4: 7_000,
            frozen: true,
        },
        &crate::stage_one::ExecutionBond::digest_hex(&stage_body),
    )
    .expect("stage draft");
    let cold = crate::cold_stage::ColdStage::rehydrate(
        29,
        0,
        10_000,
        9_500,
        7_000,
        true,
        &crate::stage_one::ExecutionBond::digest_hex("cold-stage|29|0|10000|9500|7000|true"),
    )
    .expect("cold draft");
    let digest = crate::stage_one::ExecutionBond::digest_hex;
    NativeStageProof {
        stage_one: StageOneObservation {
            claim: 8,
            scope: "completion/stage-one".to_owned(),
            stage,
            copied_refused: decode_digest(digest(crate::stage_one::COPIED_BODY)),
            roles_refused: decode_digest(digest(crate::stage_one::ROLES_BODY)),
            freeze_refused: decode_digest(digest(crate::stage_one::FREEZE_BODY)),
            short_bound_refused: decode_digest(digest(crate::stage_one::SHORT_BODY)),
            swapped_refused: decode_digest(digest(crate::stage_one::SWAPPED_BODY)),
        },
        cold: ColdStageObservation {
            claim: 9,
            scope: "completion/cold-stage".to_owned(),
            stage: cold,
            scripted_refused: decode_digest(digest(crate::cold_stage::SCRIPTED_BODY)),
            basis_refused: decode_digest(digest(crate::cold_stage::BASIS_BODY)),
        },
    }
}

fn decode_digest(hex: String) -> crate::stage_one::ExecutionBond {
    crate::stage_one::ExecutionBond::decode(&hex).expect("digest hex")
}
