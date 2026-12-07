// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::path::Path;

fn child() -> bool {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            true
        }
        Some("honest") => {
            super::print_record(&crate::converge::run("honest").expect("honest"));
            true
        }
        Some("deliver") => {
            super::print_record(&crate::deliver::catalog("native").expect("deliver"));
            true
        }
        Some(other) => panic!("unexpected child {other}"),
        None => false,
    }
}

fn law_kept(dir: &Path) {
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "rollback removed the ledger"
    );
}

fn temp_kept(dir: &Path) {
    let temps = fs::read_dir(dir)
        .expect("dir")
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|item| item.starts_with(".n."))
        });
    assert!(temps, "the temporary was removed");
}

fn failed_preserve(dir: &Path, name: &str, extra: &[(&str, &str)]) -> String {
    super::fact(&super::spawn_env(dir, "preserve", name, extra))
}

#[test]
fn a_seal_write_temp_keeps_the_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_seal_write_temp_keeps_the_head";
    let dir = super::scratch("seal-write-temp");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_WRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_TEMP_UNLINK", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists(), "the head was removed");
    law_kept(&dir);
    temp_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_seal_rename_temp_keeps_the_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_seal_rename_temp_keeps_the_head";
    let dir = super::scratch("seal-rename-temp");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_RENAME", "1"),
            ("SIM_WORLD_NATIVE_FAIL_TEMP_UNLINK", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists(), "the head was removed");
    law_kept(&dir);
    temp_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_create_stat_keeps_the_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_create_stat_keeps_the_head";
    let dir = super::scratch("create-stat");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_CREATE_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_TEMP_UNLINK", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "the head was renamed");
    law_kept(&dir);
    temp_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_seal_create_stat_keeps_the_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_seal_create_stat_keeps_the_head";
    let dir = super::scratch("seal-create-stat");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_TEMP_UNLINK", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists(), "the head was removed");
    law_kept(&dir);
    temp_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_prior_create_does_not_keep_the_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("check") => {
            let path = std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir");
            let dir = fs::File::open(&path).expect("open");
            super::super::hooks::arm_create_stat("SIM_WORLD_NATIVE_FAIL_CREATE_STAT");
            let kept = super::super::dir::open_exclusive(&dir, ".n.prior");
            assert!(
                matches!(kept, super::super::dir::FreshCreate::Retained),
                "the older create did not keep its name"
            );
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::removal::a_prior_create_does_not_keep_the_ledger";
    let dir = super::scratch("prior-create");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "check",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_CREATE_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_TEMP_UNLINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_CREATE_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("head").exists(),
        "an absent create published the head"
    );
    assert!(
        !dir.join("ledger").exists(),
        "an older create kept the new ledger"
    );
    assert!(
        dir.join(".n.prior").exists(),
        "an unrelated temporary was removed"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lock_stat_after_drop_still_restores() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_lock_stat_after_drop_still_restores";
    let dir = super::scratch("lock-stat-after-drop");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "the flushed head remained");
    assert!(
        !dir.join("ledger").exists(),
        "an unreadable stat after the drop skipped restoration"
    );
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_ne!(super::value(&again, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_during_temp_sync_keeps_the_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_during_temp_sync_keeps_the_head";
    let dir = super::scratch("replaced-during-sync");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PRE_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_DURING_TEMP_SYNC", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists(), "the head was removed");
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_pre_seal_stat_keeps_the_marker() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_pre_seal_stat_keeps_the_marker";
    let dir = super::scratch("pre-seal-stat-replaced");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PRE_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_DURING_TEMP_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("converge-preserve").is_file(),
        "a replaced lock removed the marker"
    );
    assert!(dir.join("head").is_file(), "the head was removed");
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_release_keeps_the_marker() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_release_keeps_the_marker";
    let dir = super::scratch("release-replaced-marker");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_POST_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_LOCK_DURING_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("converge-preserve").is_file(),
        "a replaced lock removed the marker"
    );
    assert!(dir.join("head").is_file(), "the head was removed");
    assert!(!dir.join("seal").exists(), "the seal stayed");
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

fn prior_honest(dir: &Path, name: &str) {
    let first = super::fact(&super::spawn(dir, "honest", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    assert_ne!(super::value(&first, "invokes"), "0");
}

fn prior_head_restored(dir: &Path) {
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-honest".len())
            .any(|window| window == b"converge-honest"),
        "the prior ledger was not restored"
    );
    assert!(
        !ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "the failed law replaced the prior ledger"
    );
    assert_eq!(
        fs::read(dir.join("head")).expect("prior head"),
        fs::read(dir.join("head.bak")).expect("backup head"),
        "the prior head was not restored"
    );
    assert_eq!(
        fs::read(dir.join("seal")).expect("prior seal"),
        fs::read(dir.join("seal.bak")).expect("backup seal"),
        "the prior seal was not restored"
    );
}

#[test]
fn a_unreadable_stat_restores_the_prior_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_unreadable_stat_restores_the_prior_head";
    let dir = super::scratch("prior-head-seal-create");
    prior_honest(&dir, name);
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    prior_head_restored(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_unreadable_stat_after_head_sync_restores_the_prior_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_unreadable_stat_after_head_sync_restores_the_prior_head";
    let dir = super::scratch("prior-head-sync");
    prior_honest(&dir, name);
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    prior_head_restored(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_lock_keeps_the_receipts() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_lock_keeps_the_receipts";
    let dir = super::scratch("replaced-post-marker");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_POST_MARKER", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("head").is_file(),
        "the replacement removed the head"
    );
    assert!(
        dir.join("seal").is_file(),
        "the replacement removed the seal"
    );
    assert!(
        dir.join("converge-preserve").is_file(),
        "the replacement removed the marker"
    );
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_receipt_sync_precedes_the_replacement() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_receipt_sync_precedes_the_replacement";
    let dir = super::scratch("receipt-sync-before-replace");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_AFTER_RECEIPT_UNLINK", "1"),
            ("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "the withdrawn head remained");
    assert!(!dir.join("seal").exists(), "the withdrawn seal remained");
    assert!(
        dir.join("withdraw-synced").is_file(),
        "the directory sync did not run"
    );
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_linked_open_error_keeps_the_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_linked_open_error_keeps_the_head";
    let dir = super::scratch("linked-open-error");
    let failed = failed_preserve(
        &dir,
        name,
        &[("SIM_WORLD_NATIVE_FAIL_OPEN_AFTER_LINK", "1")],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("head").is_file(),
        "the open error removed the head"
    );
    assert!(!dir.join("seal").exists(), "the seal was published");
    law_kept(&dir);
    temp_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_standing_keeps_the_marker() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_standing_keeps_the_marker";
    let dir = super::scratch("replaced-standing");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_STANDING", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("converge-preserve").is_file(),
        "the replaced lock removed the marker"
    );
    assert!(
        dir.join("head").is_file(),
        "the replaced lock removed the head"
    );
    assert!(
        dir.join("seal").is_file(),
        "the replaced lock removed the seal"
    );
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_before_rename_keeps_the_ledger() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_before_rename_keeps_the_ledger";
    let dir = super::scratch("replaced-before-rename");
    prior_honest(&dir, name);
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_first_install_replacement_keeps_the_ledger() {
    if child() {
        return;
    }
    let name =
        "converge::native_store::tests::removal::a_first_install_replacement_keeps_the_ledger";
    let dir = super::scratch("first-install-replaced");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    law_kept(&dir);
    assert!(!dir.join("head").exists(), "the head was published");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_linked_absent_error_keeps_the_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_linked_absent_error_keeps_the_head";
    let dir = super::scratch("linked-absent");
    let failed = failed_preserve(
        &dir,
        name,
        &[("SIM_WORLD_NATIVE_FAIL_OPEN_LINKED_ABSENT", "1")],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("head").is_file(),
        "a post-link open error removed the head"
    );
    assert!(!dir.join("seal").exists(), "the seal was published");
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_prelink_absent_error_drops_the_head() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_prelink_absent_error_drops_the_head";
    let dir = super::scratch("prelink-absent");
    let failed = failed_preserve(
        &dir,
        name,
        &[("SIM_WORLD_NATIVE_FAIL_OPEN_PRELINK_ABSENT", "1")],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("head").exists(),
        "a pre-link absence kept the head"
    );
    assert!(
        !dir.join("ledger").exists(),
        "a pre-link absence kept the first ledger"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_pre_seal_keeps_the_marker() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_pre_seal_keeps_the_marker";
    let dir = super::scratch("replaced-pre-seal");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_SEAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("converge-preserve").is_file(),
        "the replaced lock removed the marker"
    );
    assert!(dir.join("head").is_file(), "the head was removed");
    assert!(!dir.join("seal").exists(), "the seal was published");
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_post_seal_keeps_the_marker() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_post_seal_keeps_the_marker";
    let dir = super::scratch("replaced-post-seal");
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_REPLACE_AFTER_SEAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("converge-preserve").is_file(),
        "the replaced lock removed the marker"
    );
    assert!(dir.join("head").is_file(), "the head was removed");
    assert!(dir.join("seal").is_file(), "the seal was removed");
    law_kept(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_seal_view_keeps_the_marker() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_seal_view_keeps_the_marker";
    let dir = super::scratch("replaced-seal-view");
    let first = super::fact(&super::spawn(&dir, "deliver", name));
    assert_eq!(super::value(&first, "tag"), "world/deliver-v1");
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "deliver",
        name,
        &[
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_SEAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("deliver-native").is_file(),
        "the replaced lock removed the marker"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_prior_create_restores_both_receipts() {
    if child() {
        return;
    }
    let name =
        "converge::native_store::tests::removal::a_failed_prior_create_restores_both_receipts";
    let dir = super::scratch("prior-create-recover");
    prior_honest(&dir, name);
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_PRIOR_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_DROP", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    prior_head_restored(&dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_recover_keeps_the_ledger() {
    if child() {
        return;
    }
    let name = "converge::native_store::tests::removal::a_replaced_recover_keeps_the_ledger";
    let dir = super::scratch("replaced-recover");
    prior_honest(&dir, name);
    let failed = failed_preserve(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_PRIOR_CREATE", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_RECOVER", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
        ],
    );
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("converge-preserve").is_file(), "marker removed");
    assert_ne!(
        fs::read(dir.join("ledger")).expect("ledger"),
        fs::read(dir.join("ledger.bak")).expect("backup"),
        "recovery overwrote the ledger"
    );
    law_kept(&dir);
    assert!(!dir.join("head").exists(), "the withdrawn head remained");
    let _ = fs::remove_dir_all(dir);
}
