// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Owner observations support 6 reads.
//!
//! The completion caller passes the stage-one run and the cold run it
//! already checked. A succession-log line is not that observation. A
//! missing observation, a refused mutant, or a floor miss is the same gap.

use super::super::CompletionGap;
use crate::cold_stage::ColdStage;
use crate::stage_one::StageOne;

/// Stage-one run the owner checked, with the mutant outcomes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StageOneObservation {
    /// Claim this run admitted. Support 6 requires 8.
    pub claim: u8,
    /// Scope this run admitted. Support 6 requires `completion/stage-one`.
    pub scope: String,
    /// Numbers and review roles `stage_one::execute` returned.
    pub stage: StageOne,
    /// `copied_prediction_is_refused` returned `Ok`.
    pub copied_refused: bool,
    /// `same_role_is_refused` returned `Ok`.
    pub roles_refused: bool,
    /// `unreviewed_freeze_is_refused` returned `Ok`.
    pub freeze_refused: bool,
    /// `short_bound_is_refused` returned `Ok`.
    pub short_bound_refused: bool,
    /// `swapped_set_is_refused` returned `Ok`.
    pub swapped_refused: bool,
}

/// Cold run the owner checked, with the mutant outcomes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ColdStageObservation {
    /// Claim this run admitted. Support 6 requires 9.
    pub claim: u8,
    /// Scope this run admitted. Support 6 requires `completion/cold-stage`.
    pub scope: String,
    /// Numbers `cold_stage::execute` returned.
    pub stage: ColdStage,
    /// `scripted_receipt_is_refused` returned `Ok`.
    pub scripted_refused: bool,
    /// `contradictory_basis_is_false_reuse` returned `Ok`.
    pub basis_refused: bool,
}

/// Both owner observations support 6 requires together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeStageProof {
    /// Reviewed stage-one observation.
    pub stage_one: StageOneObservation,
    /// Loaded cold-stage observation.
    pub cold: ColdStageObservation,
}

impl NativeStageProof {
    /// Stable identity of the observation the seal digest mixes in.
    #[must_use]
    pub fn digest_token(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.stage_one.claim,
            self.stage_one.scope,
            self.stage_one.stage.subject,
            self.stage_one.stage.author,
            self.stage_one.stage.reviewer,
            self.stage_one.stage.denominator,
            self.stage_one.stage.d1,
            self.stage_one.stage.d2,
            self.stage_one.stage.d4,
            self.stage_one.stage.frozen,
            self.stage_one.copied_refused,
            self.stage_one.roles_refused,
            self.stage_one.freeze_refused,
            self.stage_one.short_bound_refused,
            self.stage_one.swapped_refused,
            self.cold.claim,
            self.cold.scope,
            self.cold.stage.denominator,
            self.cold.stage.false_reuse,
            self.cold.stage.d1,
            self.cold.stage.d2,
            self.cold.stage.d4,
            self.cold.stage.reuse_disabled,
            self.cold.scripted_refused,
            self.cold.basis_refused,
        )
    }

    /// Inverse of `digest_token` for a process that already ran both stages.
    #[must_use]
    pub fn parse_token(token: &str) -> Option<Self> {
        let mut parts = token.split(':');
        let proof = Self {
            stage_one: StageOneObservation {
                claim: parts.next()?.parse().ok()?,
                scope: parts.next()?.to_owned(),
                stage: StageOne {
                    subject: parts.next()?.to_owned(),
                    author: parts.next()?.to_owned(),
                    reviewer: parts.next()?.to_owned(),
                    denominator: parts.next()?.parse().ok()?,
                    d1: parts.next()?.parse().ok()?,
                    d2: parts.next()?.parse().ok()?,
                    d4: parts.next()?.parse().ok()?,
                    frozen: flag(parts.next()?)?,
                },
                copied_refused: flag(parts.next()?)?,
                roles_refused: flag(parts.next()?)?,
                freeze_refused: flag(parts.next()?)?,
                short_bound_refused: flag(parts.next()?)?,
                swapped_refused: flag(parts.next()?)?,
            },
            cold: ColdStageObservation {
                claim: parts.next()?.parse().ok()?,
                scope: parts.next()?.to_owned(),
                stage: ColdStage {
                    denominator: parts.next()?.parse().ok()?,
                    false_reuse: parts.next()?.parse().ok()?,
                    d1: parts.next()?.parse().ok()?,
                    d2: parts.next()?.parse().ok()?,
                    d4: parts.next()?.parse().ok()?,
                    reuse_disabled: flag(parts.next()?)?,
                },
                scripted_refused: flag(parts.next()?)?,
                basis_refused: flag(parts.next()?)?,
            },
        };
        parts.next().is_none().then_some(proof)
    }
}

fn flag(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Refuses a native bundle whose owner did not pass both stage observations.
pub(super) fn support(proof: Option<&NativeStageProof>, gaps: &mut Vec<CompletionGap>) {
    if !proof.is_some_and(holds) {
        gaps.push(CompletionGap {
            claim: 6,
            reason: "support-6".to_owned(),
        });
    }
}

fn holds(proof: &NativeStageProof) -> bool {
    let stage = &proof.stage_one.stage;
    let cold = &proof.cold.stage;
    proof.stage_one.claim == 8
        && proof.stage_one.scope == "completion/stage-one"
        && stage.denominator == 40
        && stage.d1 == 10_000
        && stage.d2 >= 9_500
        && stage.d4 >= 7_000
        && stage.frozen
        && hex64(&stage.author)
        && hex64(&stage.reviewer)
        && hex64(&stage.subject)
        && stage.author != stage.reviewer
        && proof.stage_one.copied_refused
        && proof.stage_one.roles_refused
        && proof.stage_one.freeze_refused
        && proof.stage_one.short_bound_refused
        && proof.stage_one.swapped_refused
        && proof.cold.claim == 9
        && proof.cold.scope == "completion/cold-stage"
        && cold.denominator == 29
        && cold.false_reuse == 0
        && cold.d1 == 10_000
        && cold.d2 == 9_500
        && cold.d4 == 7_000
        && cold.reuse_disabled
        && proof.cold.scripted_refused
        && proof.cold.basis_refused
}

fn hex64(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
