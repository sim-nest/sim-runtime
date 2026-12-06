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

#[test]
fn a_pre_seal_lock_stat_does_not_leave_the_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::receipt::a_pre_seal_lock_stat_does_not_leave_the_head";
    let dir = super::scratch("pre-seal-stat");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_PRE_SEAL_LOCK_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "a pre-seal stat left the head");
    assert!(!dir.join("seal").exists());
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_generation_change_before_the_view_keeps_the_new_receipts() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") | Some("honest") => {
            let case = std::env::var("SIM_WORLD_NATIVE_CHILD").expect("child");
            super::print_record(&crate::converge::run(&case).expect("case"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_generation_change_before_the_view_keeps_the_new_receipts";
    let dir = super::scratch("generation-before");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_REWRITE_BEFORE_VIEW", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-honest".len())
            .any(|window| window == b"converge-honest"),
        "rollback replaced the new ledger"
    );
    assert_ne!(
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("head.bak")).expect("backup"),
        "rollback copied the backup head"
    );
    assert_eq!(
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("seal")).expect("seal")
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_standing_generation_read_does_not_leave_the_receipts() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_standing_generation_read_does_not_leave_the_receipts";
    let dir = super::scratch("standing-generation");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_STANDING_GENERATION", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("head").exists(),
        "a generation read left the head"
    );
    assert!(
        !dir.join("seal").exists(),
        "a generation read left the seal"
    );
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_receipt_reopen_uses_the_held_descriptors() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_receipt_reopen_uses_the_held_descriptors";
    let dir = super::scratch("held-receipt");
    let wrote = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_RECEIPT_REOPEN", "1")],
    ));
    assert_eq!(super::value(&wrote, "tag"), "world/converge-v1");
    assert_ne!(super::value(&wrote, "invokes"), "0");
    assert!(
        dir.join("head").is_file(),
        "reopen failure removed the head"
    );
    assert!(
        dir.join("seal").is_file(),
        "reopen failure removed the seal"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_generation_change_at_the_seal_read_keeps_the_attempt() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("honest") => {
            super::print_record(&crate::converge::run("honest").expect("honest"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_generation_change_at_the_seal_read_keeps_the_attempt";
    let dir = super::scratch("seal-generation");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_REWRITE_SEAL_GENERATION", "1")],
    ));
    assert_kept_attempt(&dir, &failed);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_generation_reread_does_not_withdraw_the_receipts() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("honest") => {
            super::print_record(&crate::converge::run("honest").expect("honest"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_generation_reread_does_not_withdraw_the_receipts";
    let dir = super::scratch("generation-reread");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_REWRITE_BEFORE_VIEW", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REREAD_GENERATION", "1"),
        ],
    ));
    assert_kept_attempt(&dir, &failed);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_standing_reread_does_not_withdraw_the_receipts() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("honest") => {
            super::print_record(&crate::converge::run("honest").expect("honest"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::receipt::a_standing_reread_does_not_withdraw_the_receipts";
    let dir = super::scratch("standing-reread");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_REWRITE_STANDING_GENERATION", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REREAD_GENERATION", "1"),
        ],
    ));
    assert_kept_attempt(&dir, &failed);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_post_seal_lock_stat_does_not_leave_the_receipts() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::receipt::a_post_seal_lock_stat_does_not_leave_the_receipts";
    let dir = super::scratch("post-seal-stat");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_POST_SEAL_LOCK_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "a stat error left the head");
    assert!(!dir.join("seal").exists(), "a stat error left the seal");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_oversized_receipt_is_not_success() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_oversized_receipt_is_not_success";
    let dir = super::scratch("oversized-receipt");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_EXTEND_HELD_HEAD", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "an oversized head remained");
    assert!(!dir.join("seal").exists(), "an oversized seal remained");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_standing_lock_stat_does_not_leave_the_receipts() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::receipt::a_standing_lock_stat_does_not_leave_the_receipts";
    let dir = super::scratch("standing-lock-stat");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_STANDING_LOCK_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "a stat error left the head");
    assert!(!dir.join("seal").exists(), "a stat error left the seal");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_lock_during_release_keeps_the_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::receipt::a_replaced_lock_during_release_keeps_the_head";
    let dir = super::scratch("release-replaced");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_POST_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_LOCK_DURING_RELEASE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists(), "a replaced lock lost the head");
    assert!(
        !dir.join("seal").exists(),
        "the seal stayed after withdrawal"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_withdrawal_sync_keeps_the_first_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::receipt::a_failed_withdrawal_sync_keeps_the_first_ledger";
    let dir = super::scratch("withdraw-sync");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_WITHDRAW_DIR_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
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
fn a_withdraw_lock_stat_does_not_leave_the_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::receipt::a_withdraw_lock_stat_does_not_leave_the_head";
    let dir = super::scratch("withdraw-lock-stat");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLISHED_GENERATION", "1"),
            ("SIM_WORLD_NATIVE_FAIL_WITHDRAW_LOCK_STAT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "a stat error left the head");
    assert!(!dir.join("seal").exists(), "a stat error left the seal");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_withdraw_sync_keeps_the_first_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_withdraw_sync_keeps_the_first_ledger";
    let dir = super::scratch("withdraw-gen-sync");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLISHED_GENERATION", "1"),
            ("SIM_WORLD_NATIVE_FAIL_WITHDRAW_DIR_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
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
fn a_failed_head_unlink_keeps_the_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_failed_head_unlink_keeps_the_ledger";
    let dir = super::scratch("head-unlink");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC", "1"),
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
fn a_absent_seal_on_release_removes_the_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_absent_seal_on_release_removes_the_head";
    let dir = super::scratch("absent-seal-release");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_POST_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_DROP_SEAL_BEFORE_RELEASE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "an absent seal left the head");
    assert!(!dir.join("seal").exists());
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_standing_lock_stat_removes_the_marker() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::receipt::a_standing_lock_stat_removes_the_marker";
    let dir = super::scratch("standing-marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_STANDING_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("converge-preserve").exists(),
        "a stat error left the marker"
    );
    assert!(!dir.join("head").exists(), "a stat error left the head");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

fn assert_kept_attempt(dir: &std::path::Path, failed: &str) {
    assert_eq!(super::value(failed, "reason"), "native-unretained");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-honest".len())
            .any(|window| window == b"converge-honest"),
        "rollback replaced the new ledger"
    );
    assert_ne!(
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("head.bak")).expect("backup"),
        "rollback copied the backup head"
    );
    assert_eq!(
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("seal")).expect("seal")
    );
}
