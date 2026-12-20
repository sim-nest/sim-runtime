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
    inputs_for(&super::linux_native_tests::succession_log(true))
}

pub(super) fn inputs_for(
    log: &str,
) -> (
    super::super::SelectedRoadmap,
    super::super::RebuiltExecution,
    super::super::EvidenceCatalog,
    super::super::CheckerCatalog,
    Vec<super::super::AuthorityTransfer>,
) {
    let mut inputs = super::linux_native_tests::native_inputs(log);
    let occurrence = inputs.2.final_world.value.clone();
    inputs.2.stages = Some(observed_proof());
    assert_eq!(
        inputs
            .2
            .stages
            .as_ref()
            .expect("stage proof")
            .stage_one
            .stage
            .occurrence,
        occurrence
    );
    inputs.2.cleanup = Some(shared_cleanup());
    inputs
}

fn shared_cleanup() -> super::super::NativeCleanup {
    static HELD: OnceLock<super::super::NativeCleanup> = OnceLock::new();
    HELD.get_or_init(|| {
        super::super::native_cleanup::with_native_dir(|| {
            super::super::observe_native_cleanup("world-final").expect("native cleanup")
        })
    })
    .clone()
}

pub(super) fn observed_proof() -> NativeStageProof {
    static PROOF: OnceLock<NativeStageProof> = OnceLock::new();
    PROOF
        .get_or_init(|| issue_observed_proof("world-final"))
        .clone()
}

pub(super) fn issue_observed_proof(occurrence: &str) -> NativeStageProof {
    super::super::native_join::issue_for(occurrence).expect("stage owners")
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
            occurrence: "world-final".to_owned(),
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
    let cold = crate::cold_stage::ColdStage::rehydrate(
        crate::cold_stage::ColdDraft {
            occurrence: "world-final".to_owned(),
            denominator: 29,
            false_reuse: 0,
            d1: 10_000,
            d2: 9_500,
            d4: 7_000,
            reuse_disabled: true,
        },
        &"0".repeat(64),
    )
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
    let occurrence = "world-final".to_owned();
    let subject = hex('a');
    let author = hex('b');
    let reviewer = hex('c');
    let stage_body =
        format!("stage-one|{occurrence}|{subject}|40|{author}|{reviewer}|10000|9500|7000|true");
    let stage = crate::stage_one::StageOne::rehydrate(
        crate::stage_one::StageDraft {
            occurrence: occurrence.clone(),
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
        crate::cold_stage::ColdDraft {
            occurrence,
            denominator: 29,
            false_reuse: 0,
            d1: 10_000,
            d2: 9_500,
            d4: 7_000,
            reuse_disabled: true,
        },
        &crate::stage_one::ExecutionBond::digest_hex(
            "cold-stage|world-final|29|0|10000|9500|7000|true",
        ),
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

#[test]
fn another_subjects_observation_stays_support_6() {
    let mut inputs = qualified_inputs();
    inputs.2.final_world.value = "other-subject".to_owned();
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("another subject");
    assert!(
        gaps.iter()
            .any(|gap| gap.claim == 6 && gap.reason == "support-6"),
        "{gaps:?}"
    );
}

#[test]
fn a_cleanup_for_another_subject_keeps_support_9_open() {
    let mut inputs = qualified_inputs();
    inputs.2.cleanup = Some(super::super::native_cleanup::with_native_dir(|| {
        super::super::observe_native_cleanup("other-subject").expect("other cleanup")
    }));
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("cleanup for another subject");
    assert!(
        gaps.iter()
            .all(|gap| gap.claim == 20 && gap.reason == "support-9"),
        "{gaps:?}"
    );
}

#[test]
fn a_missing_cleanup_observation_keeps_support_9_open() {
    let mut inputs = qualified_inputs();
    assert!(inputs.2.cleanup.as_ref().is_some_and(|trace| trace.holds()));
    inputs.2.cleanup = None;
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("cleanup observation is required");
    assert!(
        gaps.iter()
            .all(|gap| gap.claim == 20 && gap.reason == "support-9"),
        "{gaps:?}"
    );
}

#[test]
fn linux_cleanup_refuses_five_second_silence() {
    super::super::native_cleanup::silence_is_refused().expect("five second silence");
}

#[test]
fn an_open_command_log_is_not_a_seal_and_a_closed_log_keeps_support_10() {
    let open = command_log(true);
    assert_eq!(open.matches("#(world/succession-v1 ").count(), 2, "{open}");
    assert_eq!(open.matches("#(world/fresh-v1 ").count(), 2, "{open}");
    let open_reasons = gap_reasons(&open);
    assert!(
        open_reasons.iter().all(|reason| !reason.starts_with("ok ")),
        "{open_reasons:?}"
    );
    assert!(
        open_reasons.iter().any(|reason| reason == "support-9"),
        "{open_reasons:?}"
    );
    assert!(
        open_reasons.iter().any(|reason| reason == "support-6"),
        "{open_reasons:?}"
    );
    assert!(
        open_reasons.iter().all(|reason| reason != "support-10"),
        "{open_reasons:?}"
    );

    let closed = command_log(false);
    assert_eq!(
        closed.matches("#(world/succession-v1 ").count(),
        1,
        "{closed}"
    );
    assert_eq!(closed.matches("#(world/fresh-v1 ").count(), 0, "{closed}");
    let closed_reasons = gap_reasons(&closed);
    assert!(
        closed_reasons.iter().any(|reason| reason == "support-10"),
        "{closed_reasons:?}"
    );
    assert!(
        closed_reasons
            .iter()
            .all(|reason| !reason.starts_with("ok ")),
        "{closed_reasons:?}"
    );
}

fn gap_reasons(log: &str) -> Vec<String> {
    let inputs = super::linux_native_tests::native_inputs(log);
    match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => vec![format!("ok {:?}", seal.domain)],
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect(),
    }
}

fn command_log(open: bool) -> String {
    let root = crate::converge::native_store::private_hold_dir();
    let _clear = StageRoot(root.clone());
    crate::prove::stage_one::set_stage_observation_root(Some(root));
    if open {
        assert!(crate::prove::stage_one::begin_succession());
    }
    let export = "\
export world/succession-export-v1
linux native
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project bramble
input provider/widget observed widget-body
input remote/hostile unavailable -
";
    let change = "drift9a bramble provider/marker observed marker-next";
    let publishes = if open { 2 } else { 1 };
    for _ in 0..publishes {
        let record = crate::succeed::run(export, change).expect("succession");
        crate::prove::stage_one::publish_succession(&record).expect("publish");
    }
    if open {
        crate::fresh::run(export, change).expect("first fresh");
        crate::fresh::run(export, change).expect("second fresh");
    } else {
        crate::fresh::run(export, change).expect("closed fresh");
        crate::fresh::run(export, change).expect("closed fresh again");
    }
    crate::prove::stage_one::read_succession().expect("retained")
}

struct StageRoot(std::path::PathBuf);

impl Drop for StageRoot {
    fn drop(&mut self) {
        crate::prove::stage_one::set_stage_observation_root(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[path = "original_identity.rs"]
mod original_identity;

#[path = "delivery_scope.rs"]
mod delivery_scope;

#[path = "distinct_originals.rs"]
mod distinct_originals;

#[path = "issued_selections.rs"]
mod issued_selections;
