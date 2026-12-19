// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Returns of `derive_completion`, keyed by the final-world subject.
//!
//! The record is written at the return, with the value that return
//! produced. A caller that does not enter the function is absent. Another
//! subject's returns are not this subject's count.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use super::{CompletionGap, CompletionSeal};

type GuestReturn = Result<CompletionSeal, Vec<CompletionGap>>;
type GuestLedger = HashMap<String, Vec<GuestReturn>>;

fn ledger() -> &'static Mutex<GuestLedger> {
    static LEDGER: OnceLock<Mutex<GuestLedger>> = OnceLock::new();
    LEDGER.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lock() -> MutexGuard<'static, GuestLedger> {
    ledger()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(super) fn record(subject: &str, value: &GuestReturn) {
    lock()
        .entry(subject.to_owned())
        .or_default()
        .push(value.clone());
}

/// How many times `derive_completion` returned for this final-world subject.
#[must_use]
pub fn guest_derivation_entries(subject: &str) -> usize {
    lock().get(subject).map(Vec::len).unwrap_or(0)
}

/// Each `derive_completion` return for this final-world subject, in order.
#[must_use]
pub fn guest_derivation_returns(subject: &str) -> Vec<Result<CompletionSeal, Vec<CompletionGap>>> {
    lock().get(subject).cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    use super::super::{
        AuthorityTransfer, CheckerCatalog, EvidenceCatalog, EvidenceSetId, LinuxBoundary,
        RebuiltExecution, SelectedRoadmap, SelectedRoadmapId, WorldSealId, derive_completion,
    };
    use super::{guest_derivation_entries, guest_derivation_returns};

    fn empty(subject: &str) -> super::GuestReturn {
        let roadmap = SelectedRoadmapId {
            value: "roadmap".to_owned(),
        };
        let world = WorldSealId {
            value: subject.to_owned(),
        };
        let selected = SelectedRoadmap {
            id: roadmap.clone(),
            final_world: world.clone(),
            human_selection: String::new(),
            begin_authority: String::new(),
            source_digest: String::new(),
            sibling_dependency: None,
        };
        let state = RebuiltExecution {
            final_world: world.clone(),
            replay_digest: String::new(),
            frontier: Vec::new(),
            continuation: None,
            second_pass_work: 0,
            leases: Vec::new(),
            uncertain_effects: Vec::new(),
            artifacts: Vec::new(),
        };
        let evidence = EvidenceCatalog {
            id: EvidenceSetId {
                value: "evidence".to_owned(),
            },
            roadmap,
            final_world: world,
            source_digest: String::new(),
            replay_digest: String::new(),
            admissions: Vec::new(),
            fresh: Datum::Nil,
            releases: Vec::new(),
            linux: LinuxBoundary::Unselected,
            model_provider_credential: false,
            stages: None,
            cleanup: None,
            stage_evidence: None,
        };
        derive_completion(
            &selected,
            &state,
            &evidence,
            &CheckerCatalog::without_evidence(),
            &[] as &[AuthorityTransfer],
        )
    }

    #[test]
    fn each_subject_keeps_the_return_it_produced() {
        let before_a = guest_derivation_entries("guest-entry-a");
        let before_b = guest_derivation_entries("guest-entry-b");
        let returned_a = empty("guest-entry-a");
        let returned_b = empty("guest-entry-b");
        assert!(
            returned_a
                .as_ref()
                .expect_err("empty evidence is a gap")
                .iter()
                .any(|gap| gap.reason == "claim-unproved")
        );
        assert!(returned_b.is_err());
        assert_eq!(guest_derivation_entries("guest-entry-a"), before_a + 1);
        assert_eq!(guest_derivation_entries("guest-entry-b"), before_b + 1);
        assert_eq!(
            guest_derivation_returns("guest-entry-a").last(),
            Some(&returned_a)
        );
        assert_eq!(
            guest_derivation_returns("guest-entry-b").last(),
            Some(&returned_b)
        );
        let returned_again = empty("guest-entry-a");
        assert_eq!(guest_derivation_entries("guest-entry-a"), before_a + 2);
        assert_eq!(guest_derivation_entries("guest-entry-b"), before_b + 1);
        assert_eq!(
            guest_derivation_returns("guest-entry-a").last(),
            Some(&returned_again)
        );
    }
}
