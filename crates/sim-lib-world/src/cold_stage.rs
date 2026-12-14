// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loaded cold comparison for the portable phase union.
//!
//! The comparison runs the prove command. That cold run skips the compare
//! gate and keeps reuse disabled. False reuse stays zero only when the
//! loaded D1, D2, and D4 rows meet the frozen bounds. A scripted command
//! receipt is refused before launch and is not a member of the denominator.

use crate::WorldError;
use crate::stage_one::ExecutionBond;

pub(crate) const SCRIPTED_BODY: &str = "scripted-refused|conclusion/01";
pub(crate) const BASIS_BODY: &str = "basis-refused";

/// Numbers observed by one loaded cold comparison.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColdStage {
    /// Pack subject this execution was bound to. Empty is not support 6.
    pub occurrence: String,
    /// Phase gates in the public cold run.
    pub denominator: u64,
    /// False reuse summed from the loaded assay rows.
    pub false_reuse: u64,
    /// Unaffected basis points of D1.
    pub d1: u64,
    /// Unaffected basis points of D2.
    pub d2: u64,
    /// Unaffected basis points of D4.
    pub d4: u64,
    /// Whether that cold run kept reuse disabled.
    pub reuse_disabled: bool,
    bond: ExecutionBond,
}

impl ColdStage {
    /// Reports whether this value still matches the bond `execute` issued.
    #[must_use]
    pub fn execution_holds(&self) -> bool {
        self.bond.matches(&self.bond_body())
    }

    pub(crate) fn bond_hex(&self) -> String {
        self.bond.encode()
    }

    pub(crate) fn rehydrate(draft: ColdDraft, bond_hex: &str) -> Option<Self> {
        Some(Self {
            occurrence: draft.occurrence,
            denominator: draft.denominator,
            false_reuse: draft.false_reuse,
            d1: draft.d1,
            d2: draft.d2,
            d4: draft.d4,
            reuse_disabled: draft.reuse_disabled,
            bond: ExecutionBond::decode(bond_hex)?,
        })
    }

    fn bond_body(&self) -> String {
        format!(
            "cold-stage|{}|{}|{}|{}|{}|{}|{}",
            self.occurrence,
            self.denominator,
            self.false_reuse,
            self.d1,
            self.d2,
            self.d4,
            self.reuse_disabled
        )
    }
}

/// Field values `rehydrate` stores before qualification checks the bond.
pub(crate) struct ColdDraft {
    pub(crate) occurrence: String,
    pub(crate) denominator: u64,
    pub(crate) false_reuse: u64,
    pub(crate) d1: u64,
    pub(crate) d2: u64,
    pub(crate) d4: u64,
    pub(crate) reuse_disabled: bool,
}

/// Runs the loaded cold comparison.
///
/// # Errors
/// Returns an error when the denominator is incomplete or the loaded records
/// miss the frozen bounds.
pub fn execute() -> Result<ColdStage, WorldError> {
    execute_for("")
}

/// Runs the loaded cold comparison for one selected occurrence.
///
/// The bond covers that occurrence. Rewriting the occurrence afterwards
/// does not keep the bond. An empty occurrence is the assay command.
///
/// # Errors
/// Returns an error when the denominator is incomplete or the loaded records
/// miss the frozen bounds.
pub fn execute_for(occurrence: &str) -> Result<ColdStage, WorldError> {
    let _publication = super::PublicationHold::enter();
    let observed = super::super::union::execute_cold_stage(occurrence)?;
    let mut stage = ColdStage {
        occurrence: occurrence.to_owned(),
        denominator: observed.denominator,
        false_reuse: observed.false_reuse,
        d1: observed.d1,
        d2: observed.d2,
        d4: observed.d4,
        reuse_disabled: observed.reuse_disabled,
        bond: ExecutionBond::invalid(),
    };
    stage.bond = ExecutionBond::issue(&stage.bond_body());
    Ok(stage)
}

/// Refuses one scripted command receipt before launch.
///
/// # Errors
/// Returns an error when that receipt is admitted.
pub fn scripted_receipt_is_refused(leaf: &str) -> Result<ExecutionBond, WorldError> {
    super::super::scripted_receipt_is_refused(leaf)?;
    Ok(ExecutionBond::issue(&format!("scripted-refused|{leaf}")))
}

/// Counts a basis that disagrees with its affected set as false reuse.
///
/// # Errors
/// Returns an error when the disagreement is not counted.
pub fn contradictory_basis_is_false_reuse() -> Result<ExecutionBond, WorldError> {
    super::super::union::contradictory_basis_is_false_reuse()?;
    Ok(ExecutionBond::issue(BASIS_BODY))
}
