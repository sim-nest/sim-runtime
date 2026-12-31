// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::derive_completion;
use super::linux_native_tests::succession_log;
use super::linux_stage_lines::inputs_for;

fn reasons(log: &str) -> Vec<String> {
    let inputs = inputs_for(log);
    match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => vec![format!("ok {:?}", seal.domain)],
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect(),
    }
}

fn second_land_line(log: &str) -> &str {
    log.lines()
        .filter(|line| line.starts_with("#(world/land-checkout-v1"))
        .nth(1)
        .expect("second land record")
}

#[test]
fn native_journal_replay_uses_the_selected_entry() {
    // Healthy control: the selected native journal
    // entry (the second land record) seals.
    let log = succession_log(true);
    let found = reasons(&log);
    assert_eq!(found, vec!["ok LinuxNative".to_owned()], "{found:?}");
    // Changing only the selected entry's head (Git
    // HEAD held fixed: the succession records are
    // untouched) yields the native support-4 gap
    // and no other land gap.
    let second = second_land_line(&log);
    let changed = log.replacen(
        second,
        &second.replacen(
            "(head \"e178aeacff702e626af81f3e92f9bd7facd17b2a\")",
            "(head \"ffffffffffffffffffffffffffffffffffffffff\")",
            1,
        ),
        1,
    );
    assert_ne!(changed, log);
    let found = reasons(&changed);
    assert!(found.contains(&"support-4".to_owned()), "{found:?}");
    assert!(
        !found.iter().any(|reason| reason == "support-3"),
        "{found:?}"
    );
    assert!(
        !found
            .iter()
            .any(|reason| reason.starts_with("land-original")),
        "{found:?}"
    );
    // Changing only the selected entry's namespace
    // (its change id) yields the land-original gap,
    // not the journal gap: the journal check binds
    // the selected entry's head.
    let changed = log.replacen(
        second,
        &second.replacen(
            "(change \"e6fd7b2628f1ec1fdc643e42ce0b43cfa29426a3debfdf67aa4222c46f8d02ce\")",
            "(change \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\")",
            1,
        ),
        1,
    );
    assert_ne!(changed, log);
    let found = reasons(&changed);
    assert!(
        found
            .iter()
            .any(|reason| reason.starts_with("land-original")),
        "{found:?}"
    );
    assert!(!found.contains(&"support-4".to_owned()), "{found:?}");
    // Changing only the selected entry's publication
    // (its postimage) yields the support-3 gap.
    let changed = log.replacen(
        second,
        &second.replacen(
            "(postimage-sha256 \"627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5\")",
            "(postimage-sha256 \"dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd\")",
            1,
        ),
        1,
    );
    assert_ne!(changed, log);
    let found = reasons(&changed);
    assert!(found.contains(&"support-3".to_owned()), "{found:?}");
    assert!(!found.contains(&"support-4".to_owned()), "{found:?}");
    // The portable replay law is retained: the
    // portable log still reaches its own gaps.
    let found = reasons(&succession_log(false));
    assert!(found.contains(&"linux-absent".to_owned()), "{found:?}");
}
