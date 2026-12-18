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
        let (stage, cold) = Self::observations_for(occurrence);
        Some(Self {
            stage_one: stage?,
            cold: cold?,
        })
    }

    /// Reopens each stage independently from one read of the owner's bonds.
    /// A later stage can be absent while the earlier command is already proved.
    pub(crate) fn observations_for(
        occurrence: &str,
    ) -> (Option<StageOneObservation>, Option<ColdStageObservation>) {
        if occurrence.is_empty() || occurrence.contains(['|', '\n']) {
            return (None, None);
        }
        let pairs = crate::stage_one::recorded_pairs();
        (
            recorded_stage(&pairs, occurrence),
            recorded_cold(&pairs, occurrence),
        )
    }

    /// Law line for the stage observation bound to `occurrence`.
    ///
    /// The numbers are the compiled floors. This line does not read a
    /// recorded proof, a stage log row, or an author digest.
    #[must_use]
    pub(crate) fn stage_law_line(occurrence: &str) -> String {
        format_stage_line(&StageNumbers {
            occurrence,
            stage_claim: STAGE_ONE_CLAIM,
            stage_scope: STAGE_ONE_SCOPE,
            stage_denominator: STAGE_ONE_DENOMINATOR,
            stage_d1: BASIS_D1,
            stage_d2: BASIS_D2,
            stage_d4: BASIS_D4,
            stage_frozen: true,
            cold_claim: COLD_CLAIM,
            cold_scope: COLD_SCOPE,
            cold_denominator: COLD_DENOMINATOR,
            cold_false_reuse: COLD_FALSE_REUSE,
            cold_d1: BASIS_D1,
            cold_d2: BASIS_D2,
            cold_d4: BASIS_D4,
            cold_reuse_disabled: true,
        })
    }

    /// Observation line taken only from this recorded proof.
    ///
    /// The occurrence is the stage record's own occurrence. A cold record
    /// for a different occurrence is not a line. Author and reviewer digests
    /// stay in the owner record and are not copied into this line.
    #[must_use]
    pub(crate) fn observed_stage_line(&self) -> Option<String> {
        let stage = &self.stage_one.stage;
        let cold = &self.cold.stage;
        if stage.occurrence.is_empty()
            || stage.occurrence != cold.occurrence
            || self.stage_one.scope.is_empty()
            || self.cold.scope.is_empty()
        {
            return None;
        }
        Some(format_stage_line(&StageNumbers {
            occurrence: &stage.occurrence,
            stage_claim: self.stage_one.claim,
            stage_scope: &self.stage_one.scope,
            stage_denominator: stage.denominator,
            stage_d1: stage.d1,
            stage_d2: stage.d2,
            stage_d4: stage.d4,
            stage_frozen: stage.frozen,
            cold_claim: self.cold.claim,
            cold_scope: &self.cold.scope,
            cold_denominator: cold.denominator,
            cold_false_reuse: cold.false_reuse,
            cold_d1: cold.d1,
            cold_d2: cold.d2,
            cold_d4: cold.d4,
            cold_reuse_disabled: cold.reuse_disabled,
        }))
    }
}

fn recorded_stage(pairs: &[(String, String)], occurrence: &str) -> Option<StageOneObservation> {
    let copied_refused = bond_for(pairs, crate::stage_one::COPIED_BODY)?;
    let roles_refused = bond_for(pairs, crate::stage_one::ROLES_BODY)?;
    let freeze_refused = bond_for(pairs, crate::stage_one::FREEZE_BODY)?;
    let short_bound_refused = bond_for(pairs, crate::stage_one::SHORT_BODY)?;
    let swapped_refused = bond_for(pairs, crate::stage_one::SWAPPED_BODY)?;
    let prefix = format!("stage-one|{occurrence}|");
    pairs
        .iter()
        .filter(|(_, body)| body.starts_with(&prefix))
        .find_map(|(mac, body)| {
            let stage = StageOneObservation {
                claim: STAGE_ONE_CLAIM,
                scope: STAGE_ONE_SCOPE.to_owned(),
                stage: stage_from(body, mac)?,
                copied_refused,
                roles_refused,
                freeze_refused,
                short_bound_refused,
                swapped_refused,
            };
            stage_holds(&stage).then_some(stage)
        })
}

fn recorded_cold(pairs: &[(String, String)], occurrence: &str) -> Option<ColdStageObservation> {
    let scripted_refused = bond_for(pairs, crate::cold_stage::SCRIPTED_BODY)?;
    let basis_refused = bond_for(pairs, crate::cold_stage::BASIS_BODY)?;
    let prefix = format!("cold-stage|{occurrence}|");
    pairs
        .iter()
        .filter(|(_, body)| body.starts_with(&prefix))
        .find_map(|(mac, body)| {
            let cold = ColdStageObservation {
                claim: COLD_CLAIM,
                scope: COLD_SCOPE.to_owned(),
                stage: cold_from(body, mac)?,
                scripted_refused,
                basis_refused,
            };
            cold_holds(&cold).then_some(cold)
        })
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

pub(crate) const STAGE_ONE_CLAIM: u8 = 8;
pub(crate) const STAGE_ONE_SCOPE: &str = "completion/stage-one";
pub(crate) const STAGE_ONE_DENOMINATOR: u64 = 40;
pub(crate) const BASIS_D1: u64 = 10_000;
pub(crate) const BASIS_D2: u64 = 9_500;
pub(crate) const BASIS_D4: u64 = 7_000;
pub(crate) const COLD_CLAIM: u8 = 9;
pub(crate) const COLD_SCOPE: &str = "completion/cold-stage";
pub(crate) const COLD_DENOMINATOR: u64 = 29;
pub(crate) const COLD_FALSE_REUSE: u64 = 0;

fn holds(proof: &NativeStageProof) -> bool {
    stage_holds(&proof.stage_one) && cold_holds(&proof.cold)
}

fn stage_holds(observation: &StageOneObservation) -> bool {
    let stage = &observation.stage;
    observation.claim == STAGE_ONE_CLAIM
        && observation.scope == STAGE_ONE_SCOPE
        && stage.execution_holds()
        && observation.refusals_hold()
        && stage.denominator == STAGE_ONE_DENOMINATOR
        && stage.d1 == BASIS_D1
        && stage.d2 >= BASIS_D2
        && stage.d4 >= BASIS_D4
        && stage.frozen
        && hex64(&stage.author)
        && hex64(&stage.reviewer)
        && hex64(&stage.subject)
        && stage.author != stage.reviewer
}

fn cold_holds(observation: &ColdStageObservation) -> bool {
    let cold = &observation.stage;
    observation.claim == COLD_CLAIM
        && observation.scope == COLD_SCOPE
        && cold.execution_holds()
        && observation.refusals_hold()
        && cold.denominator == COLD_DENOMINATOR
        && cold.false_reuse == COLD_FALSE_REUSE
        && cold.d1 == BASIS_D1
        && cold.d2 == BASIS_D2
        && cold.d4 == BASIS_D4
        && cold.reuse_disabled
}

fn hex64(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

struct StageNumbers<'a> {
    occurrence: &'a str,
    stage_claim: u8,
    stage_scope: &'a str,
    stage_denominator: u64,
    stage_d1: u64,
    stage_d2: u64,
    stage_d4: u64,
    stage_frozen: bool,
    cold_claim: u8,
    cold_scope: &'a str,
    cold_denominator: u64,
    cold_false_reuse: u64,
    cold_d1: u64,
    cold_d2: u64,
    cold_d4: u64,
    cold_reuse_disabled: bool,
}

fn format_stage_line(numbers: &StageNumbers<'_>) -> String {
    format!(
        "occurrence {occurrence}\nstage-claim {stage_claim}\nstage-scope {stage_scope}\nstage-denominator {stage_denominator}\nstage-d1 {stage_d1}\nstage-d2 {stage_d2}\nstage-d4 {stage_d4}\nstage-frozen {stage_frozen}\ncold-claim {cold_claim}\ncold-scope {cold_scope}\ncold-denominator {cold_denominator}\ncold-false-reuse {cold_false_reuse}\ncold-d1 {cold_d1}\ncold-d2 {cold_d2}\ncold-d4 {cold_d4}\ncold-reuse-disabled {cold_reuse_disabled}",
        occurrence = numbers.occurrence,
        stage_claim = numbers.stage_claim,
        stage_scope = numbers.stage_scope,
        stage_denominator = numbers.stage_denominator,
        stage_d1 = numbers.stage_d1,
        stage_d2 = numbers.stage_d2,
        stage_d4 = numbers.stage_d4,
        stage_frozen = flag_text(numbers.stage_frozen),
        cold_claim = numbers.cold_claim,
        cold_scope = numbers.cold_scope,
        cold_denominator = numbers.cold_denominator,
        cold_false_reuse = numbers.cold_false_reuse,
        cold_d1 = numbers.cold_d1,
        cold_d2 = numbers.cold_d2,
        cold_d4 = numbers.cold_d4,
        cold_reuse_disabled = flag_text(numbers.cold_reuse_disabled),
    )
}

fn flag_text(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

#[cfg(test)]
mod tests {
    use super::{NativeStageProof, StageNumbers, format_stage_line};

    #[test]
    fn a_higher_stage_d2_differs_from_the_law_line() {
        let law = NativeStageProof::stage_law_line("occ-1");
        assert_eq!(format_stage_line(&law_numbers("occ-1")), law);
        let mut higher = law_numbers("occ-1");
        higher.stage_d2 += 1;
        assert_ne!(format_stage_line(&higher), law);
        assert!(!law.contains("deliver/native"), "{law}");
    }

    fn law_numbers(occurrence: &str) -> StageNumbers<'_> {
        StageNumbers {
            occurrence,
            stage_claim: super::STAGE_ONE_CLAIM,
            stage_scope: super::STAGE_ONE_SCOPE,
            stage_denominator: super::STAGE_ONE_DENOMINATOR,
            stage_d1: super::BASIS_D1,
            stage_d2: super::BASIS_D2,
            stage_d4: super::BASIS_D4,
            stage_frozen: true,
            cold_claim: super::COLD_CLAIM,
            cold_scope: super::COLD_SCOPE,
            cold_denominator: super::COLD_DENOMINATOR,
            cold_false_reuse: super::COLD_FALSE_REUSE,
            cold_d1: super::BASIS_D1,
            cold_d2: super::BASIS_D2,
            cold_d4: super::BASIS_D4,
            cold_reuse_disabled: true,
        }
    }
}
