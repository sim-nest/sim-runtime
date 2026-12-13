// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Owner observations support 6 reads.
//!
//! The completion caller passes the stage-one run and the cold run it
//! already checked. A succession-log line is not that observation. A
//! constructed proof with the same floors is not that observation either.
//! A missing observation, a refused mutant, or a floor miss is the same gap.

use super::super::CompletionGap;
use crate::cold_stage::ColdStage;
use crate::stage_one::{ExecutionBond, StageOne};

/// Stage-one run the owner checked, with the mutant outcomes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StageOneObservation {
    /// Claim this run admitted. Support 6 requires 8.
    pub claim: u8,
    /// Scope this run admitted. Support 6 requires `completion/stage-one`.
    pub scope: String,
    /// Numbers and review roles `stage_one::execute` returned.
    pub stage: StageOne,
    /// Bond `copied_prediction_is_refused` issued.
    pub copied_refused: ExecutionBond,
    /// Bond `same_role_is_refused` issued.
    pub roles_refused: ExecutionBond,
    /// Bond `unreviewed_freeze_is_refused` issued.
    pub freeze_refused: ExecutionBond,
    /// Bond `short_bound_is_refused` issued.
    pub short_bound_refused: ExecutionBond,
    /// Bond `swapped_set_is_refused` issued.
    pub swapped_refused: ExecutionBond,
}

impl StageOneObservation {
    /// Reports whether each mutant refusal still carries the bond that call issued.
    #[must_use]
    pub fn refusals_hold(&self) -> bool {
        self.copied_refused.matches(crate::stage_one::COPIED_BODY)
            && self.roles_refused.matches(crate::stage_one::ROLES_BODY)
            && self.freeze_refused.matches(crate::stage_one::FREEZE_BODY)
            && self
                .short_bound_refused
                .matches(crate::stage_one::SHORT_BODY)
            && self.swapped_refused.matches(crate::stage_one::SWAPPED_BODY)
    }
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
    /// Bond `scripted_receipt_is_refused` issued.
    pub scripted_refused: ExecutionBond,
    /// Bond `contradictory_basis_is_false_reuse` issued.
    pub basis_refused: ExecutionBond,
}

impl ColdStageObservation {
    /// Reports whether each mutant refusal still carries the bond that call issued.
    #[must_use]
    pub fn refusals_hold(&self) -> bool {
        self.scripted_refused
            .matches(crate::cold_stage::SCRIPTED_BODY)
            && self.basis_refused.matches(crate::cold_stage::BASIS_BODY)
    }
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
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.stage_one.claim,
            self.stage_one.scope,
            self.stage_one.stage.occurrence,
            self.stage_one.stage.subject,
            self.stage_one.stage.author,
            self.stage_one.stage.reviewer,
            self.stage_one.stage.denominator,
            self.stage_one.stage.d1,
            self.stage_one.stage.d2,
            self.stage_one.stage.d4,
            self.stage_one.stage.frozen,
            self.stage_one.stage.bond_hex(),
            self.stage_one.copied_refused.encode(),
            self.stage_one.roles_refused.encode(),
            self.stage_one.freeze_refused.encode(),
            self.stage_one.short_bound_refused.encode(),
            self.stage_one.swapped_refused.encode(),
            self.cold.claim,
            self.cold.scope,
            self.cold.stage.occurrence,
            self.cold.stage.denominator,
            self.cold.stage.false_reuse,
            self.cold.stage.d1,
            self.cold.stage.d2,
            self.cold.stage.d4,
            self.cold.stage.reuse_disabled,
            self.cold.stage.bond_hex(),
            self.cold.scripted_refused.encode(),
            self.cold.basis_refused.encode(),
        )
    }

    /// Inverse of `digest_token` when the stage owner recorded both bonds.
    ///
    /// A floors string or a copied digest is not that token. A fresh process
    /// matches the token when the stage owner recorded it under the native
    /// directory. A process with no record of the bond does not.
    #[must_use]
    pub fn parse_token(token: &str) -> Option<Self> {
        let mut parts = token.split(':');
        let proof = Self {
            stage_one: StageOneObservation {
                claim: parts.next()?.parse().ok()?,
                scope: parts.next()?.to_owned(),
                stage: StageOne::rehydrate(
                    crate::stage_one::StageDraft {
                        occurrence: parts.next()?.to_owned(),
                        subject: parts.next()?.to_owned(),
                        author: parts.next()?.to_owned(),
                        reviewer: parts.next()?.to_owned(),
                        denominator: parts.next()?.parse().ok()?,
                        d1: parts.next()?.parse().ok()?,
                        d2: parts.next()?.parse().ok()?,
                        d4: parts.next()?.parse().ok()?,
                        frozen: flag(parts.next()?)?,
                    },
                    parts.next()?,
                )?,
                copied_refused: ExecutionBond::decode(parts.next()?)?,
                roles_refused: ExecutionBond::decode(parts.next()?)?,
                freeze_refused: ExecutionBond::decode(parts.next()?)?,
                short_bound_refused: ExecutionBond::decode(parts.next()?)?,
                swapped_refused: ExecutionBond::decode(parts.next()?)?,
            },
            cold: ColdStageObservation {
                claim: parts.next()?.parse().ok()?,
                scope: parts.next()?.to_owned(),
                stage: ColdStage::rehydrate(
                    crate::cold_stage::ColdDraft {
                        occurrence: parts.next()?.to_owned(),
                        denominator: parts.next()?.parse().ok()?,
                        false_reuse: parts.next()?.parse().ok()?,
                        d1: parts.next()?.parse().ok()?,
                        d2: parts.next()?.parse().ok()?,
                        d4: parts.next()?.parse().ok()?,
                        reuse_disabled: flag(parts.next()?)?,
                    },
                    parts.next()?,
                )?,
                scripted_refused: ExecutionBond::decode(parts.next()?)?,
                basis_refused: ExecutionBond::decode(parts.next()?)?,
            },
        };
        (parts.next().is_none() && holds(&proof)).then_some(proof)
    }

    /// Stage proof the owner recorded for `occurrence`.
    ///
    /// Both the stage-one command and the cold-stage command must have
    /// recorded their bonds under the native directory. A stage line, a
    /// floors string, or one command without the other is not this proof.
    #[must_use]
    pub fn recorded_for(occurrence: &str) -> Option<Self> {
        if occurrence.is_empty() || occurrence.contains('|') || occurrence.contains('\n') {
            return None;
        }
        let pairs = crate::stage_one::recorded_pairs();
        let copied = bond_for(&pairs, crate::stage_one::COPIED_BODY)?;
        let roles = bond_for(&pairs, crate::stage_one::ROLES_BODY)?;
        let freeze = bond_for(&pairs, crate::stage_one::FREEZE_BODY)?;
        let short_bound = bond_for(&pairs, crate::stage_one::SHORT_BODY)?;
        let swapped = bond_for(&pairs, crate::stage_one::SWAPPED_BODY)?;
        let scripted = bond_for(&pairs, crate::cold_stage::SCRIPTED_BODY)?;
        let basis = bond_for(&pairs, crate::cold_stage::BASIS_BODY)?;
        let stage_prefix = format!("stage-one|{occurrence}|");
        let cold_prefix = format!("cold-stage|{occurrence}|");
        let stages: Vec<_> = pairs
            .iter()
            .filter(|(_, body)| body.starts_with(&stage_prefix))
            .collect();
        let colds: Vec<_> = pairs
            .iter()
            .filter(|(_, body)| body.starts_with(&cold_prefix))
            .collect();
        for (stage_mac, stage_body) in stages {
            for (cold_mac, cold_body) in &colds {
                let Some(stage) = stage_from(stage_body, stage_mac) else {
                    continue;
                };
                let Some(cold) = cold_from(cold_body, cold_mac) else {
                    continue;
                };
                let proof = Self {
                    stage_one: StageOneObservation {
                        claim: 8,
                        scope: "completion/stage-one".to_owned(),
                        stage,
                        copied_refused: copied,
                        roles_refused: roles,
                        freeze_refused: freeze,
                        short_bound_refused: short_bound,
                        swapped_refused: swapped,
                    },
                    cold: ColdStageObservation {
                        claim: 9,
                        scope: "completion/cold-stage".to_owned(),
                        stage: cold,
                        scripted_refused: scripted,
                        basis_refused: basis,
                    },
                };
                if holds(&proof) && bound_to(&proof, occurrence) {
                    return Some(proof);
                }
            }
        }
        None
    }
}

fn bond_for(pairs: &[(String, String)], body: &str) -> Option<ExecutionBond> {
    pairs.iter().find_map(|(mac, found)| {
        if found != body {
            return None;
        }
        let bond = ExecutionBond::decode(mac)?;
        bond.matches(body).then_some(bond)
    })
}

fn stage_from(body: &str, mac: &str) -> Option<crate::stage_one::StageOne> {
    let mut parts = body.split('|');
    if parts.next() != Some("stage-one") {
        return None;
    }
    crate::stage_one::StageOne::rehydrate(
        crate::stage_one::StageDraft {
            occurrence: parts.next()?.to_owned(),
            subject: parts.next()?.to_owned(),
            denominator: parts.next()?.parse().ok()?,
            author: parts.next()?.to_owned(),
            reviewer: parts.next()?.to_owned(),
            d1: parts.next()?.parse().ok()?,
            d2: parts.next()?.parse().ok()?,
            d4: parts.next()?.parse().ok()?,
            frozen: flag(parts.next()?)?,
        },
        mac,
    )
    .filter(|_| parts.next().is_none())
}

fn cold_from(body: &str, mac: &str) -> Option<crate::cold_stage::ColdStage> {
    let mut parts = body.split('|');
    if parts.next() != Some("cold-stage") {
        return None;
    }
    crate::cold_stage::ColdStage::rehydrate(
        crate::cold_stage::ColdDraft {
            occurrence: parts.next()?.to_owned(),
            denominator: parts.next()?.parse().ok()?,
            false_reuse: parts.next()?.parse().ok()?,
            d1: parts.next()?.parse().ok()?,
            d2: parts.next()?.parse().ok()?,
            d4: parts.next()?.parse().ok()?,
            reuse_disabled: flag(parts.next()?)?,
        },
        mac,
    )
    .filter(|_| parts.next().is_none())
}

fn flag(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Refuses support 6 unless both observations were bound to `occurrence`.
///
/// A missing proof, a floor miss, a refused mutant, a bond that does not
/// match those executions, or a proof bound to another subject is claim 6,
/// reason `support-6`. A matching log line does not clear that gap.
pub(super) fn support(
    proof: Option<&NativeStageProof>,
    occurrence: &str,
    gaps: &mut Vec<CompletionGap>,
) {
    if !proof.is_some_and(|proof| bound_to(proof, occurrence)) {
        gaps.push(CompletionGap {
            claim: 6,
            reason: "support-6".to_owned(),
        });
    }
}

fn bound_to(proof: &NativeStageProof, occurrence: &str) -> bool {
    !occurrence.is_empty()
        && proof.stage_one.stage.occurrence == occurrence
        && proof.cold.stage.occurrence == occurrence
        && holds(proof)
}

fn holds(proof: &NativeStageProof) -> bool {
    let stage = &proof.stage_one.stage;
    let cold = &proof.cold.stage;
    proof.stage_one.claim == 8
        && proof.stage_one.scope == "completion/stage-one"
        && stage.execution_holds()
        && proof.stage_one.refusals_hold()
        && stage.denominator == 40
        && stage.d1 == 10_000
        && stage.d2 >= 9_500
        && stage.d4 >= 7_000
        && stage.frozen
        && hex64(&stage.author)
        && hex64(&stage.reviewer)
        && hex64(&stage.subject)
        && stage.author != stage.reviewer
        && proof.cold.claim == 9
        && proof.cold.scope == "completion/cold-stage"
        && cold.execution_holds()
        && proof.cold.refusals_hold()
        && cold.denominator == 29
        && cold.false_reuse == 0
        && cold.d1 == 10_000
        && cold.d2 == 9_500
        && cold.d4 == 7_000
        && cold.reuse_disabled
}

fn hex64(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
