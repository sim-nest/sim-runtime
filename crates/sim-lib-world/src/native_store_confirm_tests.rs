// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

#[test]
fn a_failed_final_view_is_not_zero_work() {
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
    let name = "converge::native_store::tests::confirm::a_failed_final_view_is_not_zero_work";
    let dir = super::scratch("final-view");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    assert_eq!(
        fs::read(dir.join("withdraw-synced")).expect("synced"),
        b"synced\n"
    );
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_head_stays_when_the_lock_detaches_before_withdraw() {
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
    let name = "converge::native_store::tests::confirm::a_head_stays_when_the_lock_detaches_before_withdraw";
    let dir = super::scratch("withdraw-lock");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLISHED_LEDGER", "1"),
            ("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD_WITHDRAW", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists());
    assert!(dir.join("seal").exists(), "a replaced lock lost the seal");
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_seal_stays_when_recover_loses_the_lock() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") | Some("honest") => {
            let case = std::env::var("SIM_WORLD_NATIVE_CHILD").expect("child");
            super::print_record(&crate::converge::run(&case).expect("case"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_seal_stays_when_recover_loses_the_lock";
    let dir = super::scratch("recover-lock");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let seal = dir.join("seal");
    let inode = fs::metadata(&seal).expect("seal").ino();
    let prior = super::primary_bytes(&dir);
    let wrote = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_RESTORE", "1"),
            ("SIM_WORLD_NATIVE_DETACH_BEFORE_RECOVER_SEAL", "1"),
        ],
    ));
    super::assert_staged_generation(&dir, &prior, &wrote, "honest", name);
    assert_eq!(fs::metadata(&seal).expect("seal").ino(), inode);
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "tag"), "world/converge-v1");
    assert_eq!(super::value(&native, "case"), "native");
    assert_eq!(super::value(&native, "invokes"), "0");
    assert_eq!(super::value(&native, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_held_stat_error_keeps_the_published_name() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_held_stat_error_keeps_the_published_name";
    let parent = super::scratch("held-stat");
    let dir = parent.join("state");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HELD_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("cooperator")).expect("kept"), b"kept\n");
    let _ = fs::remove_dir_all(parent);
}

#[test]
fn a_failed_final_marker_is_not_zero_work() {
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
    let name = "converge::native_store::tests::confirm::a_failed_final_marker_is_not_zero_work";
    let dir = super::scratch("final-marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINAL_MARKER", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_seal_reread_can_publish_again() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_failed_seal_reread_can_publish_again";
    let dir = super::scratch("seal-reread");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SEAL_REREAD", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_backup_marker_is_not_zero_work() {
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
    let name = "converge::native_store::tests::confirm::a_backup_marker_is_not_zero_work";
    let dir = super::scratch("backup-marker");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    for name in ["ledger", "head", "seal"] {
        let bytes = fs::read(dir.join(name)).expect(name);
        let copy = dir.join(format!("{name}.bak"));
        fs::write(&copy, bytes).expect(name);
        let mut perms = fs::metadata(&copy).expect(name).permissions();
        perms.set_mode(0o600);
        fs::set_permissions(&copy, perms).expect(name);
    }
    fs::remove_file(dir.join("head")).expect("head");
    fs::remove_file(dir.join("seal")).expect("seal");
    fs::remove_file(dir.join("converge-preserve")).expect("marker");
    let before = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&before, "tag"), "world/converge-v1");
    assert_eq!(super::value(&before, "case"), "native");
    assert_eq!(super::value(&before, "invokes"), "0");
    assert_eq!(super::value(&before, "effects"), "0");
    let retained = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(
        super::value(&retained, "invokes"),
        super::value(&preserved, "invokes")
    );
    assert!(!dir.join("converge-preserve").exists());
    fs::remove_dir_all(dir.join("caller").join("converge").join("preserve")).expect("journal");
    let failed = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("converge-preserve").exists());
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    assert!(dir.join("seal.bak").is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lost_lock_does_not_replace_the_prior_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") | Some("honest") => {
            let case = std::env::var("SIM_WORLD_NATIVE_CHILD").expect("child");
            super::print_record(&crate::converge::run(&case).expect("case"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::confirm::a_lost_lock_does_not_replace_the_prior_ledger";
    let dir = super::scratch("prior-guard");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let prior = super::primary_bytes(&dir);
    let wrote = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_DETACH_ON_PRIOR_GUARD", "1"),
        ],
    ));
    super::assert_staged_generation(&dir, &prior, &wrote, "honest", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_second_view_removes_the_new_marker() {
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
    let name =
        "converge::native_store::tests::confirm::a_failed_second_view_removes_the_new_marker";
    let dir = super::scratch("second-view");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    for part in ["ledger", "head", "seal"] {
        let bytes = fs::read(dir.join(part)).expect(part);
        let copy = dir.join(format!("{part}.bak"));
        fs::write(&copy, bytes).expect(part);
        let mut perms = fs::metadata(&copy).expect(part).permissions();
        perms.set_mode(0o600);
        fs::set_permissions(&copy, perms).expect(part);
    }
    fs::remove_file(dir.join("head")).expect("head");
    fs::remove_file(dir.join("seal")).expect("seal");
    fs::remove_file(dir.join("converge-preserve")).expect("marker");
    let retained = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(
        super::value(&retained, "invokes"),
        super::value(&preserved, "invokes")
    );
    assert!(!dir.join("converge-preserve").exists());
    fs::remove_dir_all(dir.join("caller").join("converge").join("preserve")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SECOND_VIEW_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("converge-preserve").exists());
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    assert!(dir.join("seal.bak").is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_marker_classify_is_not_zero_work() {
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
    let name = "converge::native_store::tests::confirm::a_failed_marker_classify_is_not_zero_work";
    let dir = super::scratch("marker-classify");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    for part in ["ledger", "head", "seal"] {
        let bytes = fs::read(dir.join(part)).expect(part);
        let copy = dir.join(format!("{part}.bak"));
        fs::write(&copy, bytes).expect(part);
        let mut perms = fs::metadata(&copy).expect(part).permissions();
        perms.set_mode(0o600);
        fs::set_permissions(&copy, perms).expect(part);
    }
    fs::remove_file(dir.join("head")).expect("head");
    fs::remove_file(dir.join("seal")).expect("seal");
    fs::remove_file(dir.join("converge-preserve")).expect("marker");
    let retained = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(
        super::value(&retained, "invokes"),
        super::value(&preserved, "invokes")
    );
    assert!(!dir.join("converge-preserve").exists());
    fs::remove_dir_all(dir.join("caller").join("converge").join("preserve")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_MARKER_CLASSIFY", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("converge-preserve").exists());
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    assert!(dir.join("seal.bak").is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_blocked_withdraw_open_is_not_zero_work() {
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
    let name = "converge::native_store::tests::confirm::a_blocked_withdraw_open_is_not_zero_work";
    let dir = super::scratch("blocked-open");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_FAIL_WITHDRAW_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    assert!(!dir.join("converge-preserve").exists());
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_seal_create_leaves_no_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_failed_seal_create_leaves_no_head";
    let dir = super::scratch("seal-create");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lost_lock_during_marker_sync_keeps_the_marker() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::confirm::a_lost_lock_during_marker_sync_keeps_the_marker";
    let dir = super::scratch("marker-lock");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_DURING_MARKER_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(
        fs::read(dir.join("converge-preserve")).expect("marker"),
        b"committed\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_seal_directory_sync_leaves_no_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::confirm::a_failed_seal_directory_sync_leaves_no_head";
    let dir = super::scratch("seal-dir-sync");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_seal_reread_ignores_a_blocked_withdraw_open() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_failed_seal_reread_ignores_a_blocked_withdraw_open";
    let dir = super::scratch("withdraw-open");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_REREAD", "1"),
            ("SIM_WORLD_NATIVE_FAIL_WITHDRAW_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_directory_is_not_left_after_a_failed_sync() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("mkdir") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            println!("REPLACED {}", super::super::dir::swapped_during_remove());
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_replaced_directory_is_not_left_after_a_failed_sync";
    let parent = super::scratch("swap-remove");
    let state = parent.join("state");
    let output = super::spawn_env(
        &state,
        "mkdir",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
            ("SIM_WORLD_NATIVE_SWAP_DURING_REMOVE", "1"),
        ],
    );
    let created = super::fact(&output);
    assert_eq!(super::value(&created, "reason"), "native-unretained");
    assert!(output.contains("REPLACED true"), "{output}");
    assert!(!state.exists(), "replacement remained at the final name");
    let _ = fs::remove_dir_all(parent);
}

#[test]
fn a_second_stat_error_keeps_the_created_directory() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("mkdir") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::confirm::a_second_stat_error_keeps_the_created_directory";
    let parent = super::scratch("second-stat");
    let state = parent.join("state");
    let failed = super::fact(&super::spawn_env(
        &state,
        "mkdir",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REMOVE_STAT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(state.is_dir(), "a stat error removed the created directory");
    let _ = fs::remove_dir_all(parent);
}

#[test]
fn a_marker_without_the_journal_is_not_zero_work() {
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
    let name =
        "converge::native_store::tests::confirm::a_marker_without_the_journal_is_not_zero_work";
    let dir = super::scratch("marker-only");
    let delivered = super::fact(&super::spawn(&dir, "deliver", name));
    assert_eq!(super::value(&delivered, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&delivered, "noop"), "false");
    assert!(dir.join("head").is_file());
    fs::remove_dir_all(dir.join("caller").join("deliver").join("native")).expect("journal");
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "reason"), "native-uncommitted");
    assert!(dir.join("head").is_file());
    assert!(dir.join("seal").is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_post_seal_generation_failure_does_not_block_the_next_writer() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_post_seal_generation_failure_does_not_block_the_next_writer";
    let dir = super::scratch("post-seal-generation");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_POST_SEAL_GENERATION", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "head blocked the next writer");
    assert!(!dir.join("seal").exists(), "seal blocked the next writer");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_missing_seal_does_not_keep_the_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_missing_seal_does_not_keep_the_head";
    let dir = super::scratch("missing-seal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_DROP_SEAL_BEFORE_CLEAR", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("seal").exists());
    assert!(!dir.join("head").exists(), "a missing seal left the head");
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}
