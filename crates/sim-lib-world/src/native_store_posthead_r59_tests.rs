// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Post-head comparison: after the durable switch,
//! a head replaced by a foreign file is a residual
//! challenge only. The paused writer refuses, the
//! foreign head is preserved, the cold reader
//! refuses, and the repair record stays open for
//! the next worker - the settled parts are not
//! replayed.

use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn post_head_comparison_challenges_only_the_replaced_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::generation_tests::succession::posthead_r59::post_head_comparison_challenges_only_the_replaced_head";
    let dir = super::super::super::scratch("r59-post-head");
    let mut paused = super::PauseChild::spawn(
        &dir,
        name,
        "cooperate-finish-arrived-0",
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    );
    paused.wait_arrived();
    // The switch has landed. Replace the head with a
    // foreign file of the same size, on a new inode.
    let mut foreign = b"foreign-head-r59-".to_vec();
    foreign.resize(72, b'x');
    assert_eq!(foreign.len(), 72, "foreign head must be 72 bytes");
    fs::write(dir.join("head.foreign"), &foreign).expect("foreign head");
    fs::set_permissions(dir.join("head.foreign"), PermissionsExt::from_mode(0o600)).expect("mode");
    fs::rename(dir.join("head.foreign"), dir.join("head")).expect("replace head");
    fs::write(dir.join("cooperate-finish-release"), b"1").expect("release");
    let resumed = super::super::super::fact(&paused.finish());
    assert_eq!(
        super::super::super::value(&resumed, "reason"),
        "native-unretained",
        "{resumed}"
    );
    assert_eq!(
        fs::read(dir.join("head")).expect("foreign head"),
        foreign,
        "the post-head comparison rewrote the foreign head"
    );
    assert!(
        fs::read(dir.join("repair-deliver-native"))
            .expect("repair record")
            .starts_with(b"open "),
        "the residual was settled instead of owed to the next worker"
    );
    let cold = super::super::super::fact(&super::super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    fs::remove_dir_all(&dir).expect("scratch");
}
