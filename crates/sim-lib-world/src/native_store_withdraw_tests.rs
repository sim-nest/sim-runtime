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

#[test]
fn a_failed_already_view_removes_the_published_marker() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("deliver") => {
            super::print_record(&crate::deliver::catalog("native").expect("deliver"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_failed_already_view_removes_the_published_marker";
    let dir = super::scratch("already-view");
    let delivered = super::fact(&super::spawn(&dir, "deliver", name));
    assert_eq!(super::value(&delivered, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&delivered, "noop"), "false");
    assert!(dir.join("deliver-native").is_file());
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "deliver",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SECOND_MARKER_READ", "1"),
            ("SIM_WORLD_NATIVE_FAIL_ALREADY_VIEW_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("deliver-native").exists(),
        "the marker published by this call remained"
    );
    assert!(dir.join("head").is_file());
    assert!(dir.join("seal").is_file());
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "tag"), "world/deliver-gap-v1");
    assert_eq!(super::value(&fixed, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_already_view_keeps_the_marker() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("deliver") => {
            super::print_record(&crate::deliver::catalog("native").expect("deliver"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_replaced_already_view_keeps_the_marker";
    let dir = super::scratch("already-replaced");
    let delivered = super::fact(&super::spawn(&dir, "deliver", name));
    assert_eq!(super::value(&delivered, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&delivered, "noop"), "false");
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "deliver",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SECOND_MARKER_READ", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_SEAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("deliver-native").is_file(),
        "a replaced view removed the marker"
    );
    assert!(dir.join("head").is_file());
    assert!(dir.join("seal").is_file());
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_head_unlink_after_rename_keeps_the_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_failed_head_unlink_after_rename_keeps_the_ledger";
    let dir = super::scratch("head-sync-unlink");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HEAD_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("head").is_file(),
        "the failed unlink removed the head"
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
fn a_failed_head_withdraw_sync_keeps_the_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::withdraw::a_failed_head_withdraw_sync_keeps_the_ledger";
    let dir = super::scratch("head-withdraw-sync");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HEAD_WITHDRAW_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("head").exists(),
        "the unlink did not remove the head"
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
fn a_failed_seal_unlink_keeps_the_receipts() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_failed_seal_unlink_keeps_the_receipts";
    let dir = super::scratch("seal-unlink");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").is_file(), "rollback removed the head");
    assert!(dir.join("seal").is_file(), "rollback removed the seal");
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
fn a_failed_unscoped_retry_is_not_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_failed_unscoped_retry_is_not_zero_work";
    let dir = super::scratch("retry-seal");
    let first = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&first, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&first, "noop"), "false");
    fs::remove_file(dir.join("seal")).expect("seal");
    let missed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&missed, "reason"), "native-uncommitted");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("seal").is_file(), "the failed seal was removed");
    assert_eq!(fs::metadata(dir.join("seal")).expect("seal").len(), 0);
    assert!(
        dir.join("deliver-native").is_file(),
        "the marker was removed"
    );
    assert!(
        dir.join("caller/deliver/native").is_dir(),
        "the journal was removed"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "tag"), "world/deliver-gap-v1");
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_drop_sync_keeps_the_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_failed_drop_sync_keeps_the_ledger";
    let dir = super::scratch("drop-sync");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_DROP_HEAD_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("head").exists(),
        "the drop left the head after a failed sync"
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
fn a_temp_unlink_failure_does_not_restore() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_temp_unlink_failure_does_not_restore";
    let dir = super::scratch("temp-unlink");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD", "1"),
            ("SIM_WORLD_NATIVE_FAIL_TEMP_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "the head was renamed");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "rollback removed the ledger while the temporary remained"
    );
    let temps = fs::read_dir(&dir)
        .expect("dir")
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|item| item.starts_with(".n."))
        });
    assert!(temps, "the head temporary was removed");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_pre_seal_temp_unlink_keeps_the_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_pre_seal_temp_unlink_keeps_the_head";
    let dir = super::scratch("pre-seal-temp");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PRE_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_TEMP_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists(), "the head was removed");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "rollback removed the ledger while the temporary remained"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_drop_after_lock_still_restores() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::withdraw::a_drop_after_lock_still_restores";
    let dir = super::scratch("drop-after-lock");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_DROP_AFTER_LOCK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "the flushed head remained");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}
