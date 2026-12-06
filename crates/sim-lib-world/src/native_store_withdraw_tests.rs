// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[test]
fn a_marker_stat_after_publish_removes_the_marker() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::withdraw::a_marker_stat_after_publish_removes_the_marker";
    let dir = super::scratch("marker-after");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_AFTER_MARKER_LOCK_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("converge-preserve").exists(),
        "a stat error left the marker"
    );
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_marker_sync_stat_removes_the_marker() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_marker_sync_stat_removes_the_marker";
    let dir = super::scratch("marker-sync-stat");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_MARKER_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_SYNC_LOCK_STAT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("converge-preserve").exists(),
        "a stat error left the marker"
    );
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_head_unlink_on_seal_create_keeps_the_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_failed_head_unlink_on_seal_create_keeps_the_ledger";
    let dir = super::scratch("seal-create-unlink");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HEAD_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists(), "the head was removed");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "rollback removed the first ledger"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_unread_ledger_keeps_a_different_generation() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::withdraw::a_unread_ledger_keeps_a_different_generation";
    let dir = super::scratch("unread-generation");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLISHED_GENERATION", "1"),
            ("SIM_WORLD_NATIVE_REWRITE_SEAL_GENERATION", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("head").exists(),
        "a different generation withdrew the head"
    );
    assert!(
        dir.join("seal").exists(),
        "a different generation withdrew the seal"
    );
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "rollback removed the first ledger"
    );
    assert_eq!(
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("seal")).expect("seal")
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_post_head_unlink_keeps_the_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_post_head_unlink_keeps_the_ledger";
    let dir = super::scratch("post-head-unlink");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_POST_HEAD_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HEAD_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists(), "the head was removed");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "rollback removed the first ledger"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_missing_view_stat_removes_the_marker() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_missing_view_stat_removes_the_marker";
    let dir = super::scratch("missing-view-stat");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_MISSING_VIEW_LOCK_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("converge-preserve").exists(),
        "a stat error left the marker"
    );
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_drop_head_stat_removes_the_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_drop_head_stat_removes_the_head";
    let dir = super::scratch("drop-head-stat");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_DROP_HEAD_LOCK_STAT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "a stat error left the head");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_held_ledger_keeps_a_different_generation() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::withdraw::a_held_ledger_keeps_a_different_generation";
    let dir = super::scratch("held-ledger-generation");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_REWRITE_BEFORE_VIEW", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HELD_LEDGER", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("head").exists(),
        "a different generation withdrew the head"
    );
    assert!(
        dir.join("seal").exists(),
        "a different generation withdrew the seal"
    );
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "rollback removed the first ledger"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_held_ledger_withdraws_a_matching_generation() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::withdraw::a_held_ledger_withdraws_a_matching_generation";
    let dir = super::scratch("held-ledger-match");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HELD_LEDGER", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("head").exists(),
        "a matching generation left the head"
    );
    assert!(!dir.join("seal").exists());
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}
