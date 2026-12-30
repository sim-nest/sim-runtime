// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::derive_completion;
use super::super::guest_entries::{guest_derivation_entries, guest_derivation_returns};
use super::linux_stage_lines::qualified_inputs;

#[test]
fn guest_specific_derive_binds_its_subject() {
    // The ledger is process-global and sibling tests
    // derive on the same subject in parallel, so each
    // arm asserts its own return appears among the
    // entries added since a snapshot, never exact
    // counts.
    let (selected, state, evidence, checks, transfers) = qualified_inputs();
    let subject = evidence.final_world.value.clone();
    // Qualifying native guest: one real return,
    // recorded under the subject it binds.
    let before = guest_derivation_returns(&subject).len();
    let seal = derive_completion(&selected, &state, &evidence, &checks, &transfers)
        .expect("qualifying native guest");
    let after = guest_derivation_returns(&subject);
    assert!(after.len() > before, "no entry added for {subject}");
    assert!(
        after[before..].contains(&Ok(seal)),
        "the qualifying return was not recorded under {subject}"
    );
    // The ledger only grows, and a sibling test may
    // append between the snapshot and this read, so
    // entries are at least the snapshot length.
    assert!(guest_derivation_entries(&subject) >= after.len());
    // Bound guest with gaps: the same subject,
    // on the portable succession log, returns
    // gaps as one real return under that subject.
    let (g_selected, g_state, g_evidence, g_checks, g_transfers) =
        super::linux_stage_lines::inputs_for(&super::linux_native_tests::succession_log(false));
    assert_eq!(g_evidence.final_world.value, subject);
    let before = guest_derivation_returns(&subject).len();
    let gap_result = derive_completion(&g_selected, &g_state, &g_evidence, &g_checks, &g_transfers);
    let gaps = gap_result.expect_err("bound guest with gaps");
    assert!(gaps.iter().any(|gap| gap.reason == "linux-absent"));
    let after = guest_derivation_returns(&subject);
    assert!(after.len() > before, "no entry added for {subject}");
    assert!(
        after[before..].contains(&Err(gaps.clone())),
        "the gapped return was not recorded under {subject}"
    );
    // Wrong subject: evidence naming a different
    // final world than the selected one fails with
    // a subject mismatch, recorded under that wrong
    // subject and never under the selected one.
    let wrong = "guest-wrong-subject";
    let before_wrong = guest_derivation_returns(wrong).len();
    let before_selected = guest_derivation_returns(&subject).len();
    let mut foreign = evidence.clone();
    foreign.final_world.value = wrong.to_owned();
    let wrong_result = derive_completion(&selected, &state, &foreign, &checks, &transfers);
    let wrong_gaps = wrong_result.expect_err("wrong subject");
    assert!(
        wrong_gaps
            .iter()
            .any(|gap| gap.reason == "final-subject-mismatch"),
        "{wrong_gaps:?}"
    );
    let after_wrong = guest_derivation_returns(wrong);
    assert!(
        after_wrong[before_wrong..].contains(&Err(wrong_gaps.clone())),
        "the wrong-subject return was not recorded under {wrong}"
    );
    let after_selected = guest_derivation_returns(&subject);
    assert!(
        !after_selected[before_selected..].contains(&Err(wrong_gaps)),
        "the selected subject was credited for another subject's derive"
    );
}
