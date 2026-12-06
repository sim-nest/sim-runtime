// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[test]
fn a_post_head_lock_stat_does_not_leave_the_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::receipt::a_post_head_lock_stat_does_not_leave_the_head";
    let dir = super::scratch("post-head-stat");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_POST_HEAD_LOCK_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "a stat error left the head");
    assert!(!dir.join("seal").exists());
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_standing_view_failure_does_not_block_the_next_writer() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_standing_view_failure_does_not_block_the_next_writer";
    let dir = super::scratch("standing-view");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_STANDING_VIEW", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "standing failure left the head");
    assert!(!dir.join("seal").exists(), "standing failure left the seal");
    assert!(
        !dir.join("converge-preserve").exists(),
        "standing failure left the marker"
    );
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_generation_change_after_the_seal_keeps_the_receipts() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_generation_change_after_the_seal_keeps_the_receipts";
    let dir = super::scratch("generation-seal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_REWRITE_GENERATION", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("head").exists(),
        "a read generation change withdrew the head"
    );
    assert!(
        dir.join("seal").exists(),
        "a read generation change withdrew the seal"
    );
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}
