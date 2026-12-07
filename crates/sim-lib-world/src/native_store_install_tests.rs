// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn interrupted_publication_does_not_commit_another_law() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("umask") => {
            let _ = rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o200));
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("deliver-stop") | Some("deliver-retry") => {
            super::print_record(&crate::deliver::catalog("native").expect("deliver"));
            return;
        }
        Some("preserve") | Some("detach-head") | Some("cr") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::install::interrupted_publication_does_not_commit_another_law";
    let umask_parent = super::scratch("umask-mode");
    let umask_dir = umask_parent.join("state");
    let narrowed = super::fact(&super::spawn(&umask_dir, "umask", name));
    assert_eq!(super::value(&narrowed, "tag"), "world/converge-v1");
    assert_eq!(
        fs::metadata(&umask_dir)
            .expect("state")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(umask_dir.join("ledger"))
            .expect("ledger")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(umask_dir.join("head"))
            .expect("head")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(umask_dir.join("seal"))
            .expect("seal")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(umask_dir.join(".lock"))
            .expect("lock")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    super::assert_matching_retained(&umask_dir, "preserve", "converge", name);

    let interrupted = super::scratch("interrupted-deliver");
    let stopped = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "deliver-stop")
        .env("SIM_WORLD_NATIVE_DIR", &interrupted)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_HEAD", "1")
        .output()
        .expect("stopped deliver");
    assert_eq!(stopped.status.code(), Some(91));
    let preserved = super::fact(&super::spawn(&interrupted, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let body = fs::read(interrupted.join("ledger")).unwrap_or_default();
    assert!(
        !body
            .windows(b"deliver-native".len())
            .any(|window| window == b"deliver-native")
    );
    let fixed = super::fact(&super::spawn(&interrupted, "fixed", name));
    assert_eq!(super::value(&fixed, "reason"), "native-uncommitted");
    let retried = super::fact(&super::spawn(&interrupted, "deliver-retry", name));
    assert_eq!(super::value(&retried, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&retried, "noop"), "false");
    let fixed_again = super::fact(&super::spawn(&interrupted, "fixed", name));
    assert_eq!(super::value(&fixed_again, "noop"), "true");

    let detached = super::scratch("detach-before-head");
    let detached_line = super::fact(&super::spawn_env(
        &detached,
        "detach-head",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD", "1")],
    ));
    assert_eq!(super::value(&detached_line, "reason"), "native-unretained");
    let detached_later = super::fact(&super::spawn(&detached, "native", name));
    assert_eq!(
        super::value(&detached_later, "reason"),
        "native-uncommitted"
    );

    let cr = super::scratch("cr-ledger");
    let mut planted = b"pub ".to_vec();
    planted.extend(std::iter::repeat_n(b'a', 64));
    planted.extend(b"\r\nlock 1 1\n");
    let ledger = cr.join("ledger");
    fs::write(&ledger, &planted).expect("plant");
    fs::set_permissions(&ledger, fs::Permissions::from_mode(0o600)).expect("mode");
    let rejected = super::fact(&super::spawn(&cr, "cr", name));
    assert_eq!(super::value(&rejected, "reason"), "native-unretained");
    assert_eq!(fs::read(&ledger).expect("kept"), planted);
    assert!(!cr.join("head").exists());
    let cr_later = super::fact(&super::spawn(&cr, "native", name));
    assert_eq!(super::value(&cr_later, "reason"), "native-uncommitted");
    assert_ne!(
        fs::read(cr.join("converge-preserve")).unwrap_or_default(),
        b"committed\n"
    );
    let _ = fs::remove_dir_all(umask_parent);
    let _ = fs::remove_dir_all(interrupted);
    let _ = fs::remove_dir_all(detached);
    let _ = fs::remove_dir_all(cr);
}

fn preserve_child() -> bool {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            true
        }
        Some(other) => panic!("unexpected child {other}"),
        None => false,
    }
}

fn replaced_withdrawal(name: &str, scratch: &str, extra: &[(&str, &str)]) -> std::path::PathBuf {
    let dir = super::scratch(scratch);
    let failed = super::fact(&super::spawn_env(&dir, "preserve", name, extra));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("converge-preserve").is_file(),
        "a replaced lock removed the marker"
    );
    dir
}

#[test]
fn a_replaced_clear_keeps_the_marker() {
    if preserve_child() {
        return;
    }
    let name = "converge::native_store::tests::install::a_replaced_clear_keeps_the_marker";
    let dir = replaced_withdrawal(
        name,
        "replaced-clear",
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_CLEAR", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_STOPPED_LOCK_STAT", "1"),
        ],
    );
    assert!(
        dir.join("head").is_file(),
        "the replacement removed the head"
    );
    assert!(
        dir.join("seal").is_file(),
        "the replacement removed the seal"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_between_receipts_keeps_the_marker() {
    if preserve_child() {
        return;
    }
    let name =
        "converge::native_store::tests::install::a_replaced_between_receipts_keeps_the_marker";
    let dir = replaced_withdrawal(
        name,
        "replaced-between",
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BETWEEN_RECEIPTS", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_STOPPED_LOCK_STAT", "1"),
        ],
    );
    assert!(
        dir.join("head").is_file(),
        "the replacement removed the head"
    );
    assert!(!dir.join("seal").exists(), "the seal stayed");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_after_receipts_keeps_the_marker() {
    if preserve_child() {
        return;
    }
    let name = "converge::native_store::tests::install::a_replaced_after_receipts_keeps_the_marker";
    let dir = replaced_withdrawal(
        name,
        "replaced-after-receipts",
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_AFTER_RECEIPT_UNLINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_STOPPED_LOCK_STAT", "1"),
        ],
    );
    assert!(!dir.join("head").exists(), "the withdrawn head remained");
    assert!(!dir.join("seal").exists(), "the withdrawn seal remained");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_drop_head_keeps_the_marker() {
    if preserve_child() {
        return;
    }
    let name = "converge::native_store::tests::install::a_replaced_drop_head_keeps_the_marker";
    let dir = replaced_withdrawal(
        name,
        "replaced-drop-head",
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_DROP_HEAD", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
        ],
    );
    assert!(
        dir.join("head").is_file(),
        "the replacement removed the head"
    );
    assert!(!dir.join("seal").exists(), "the seal was published");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_withdraw_keeps_the_marker() {
    if preserve_child() {
        return;
    }
    let name = "converge::native_store::tests::install::a_replaced_withdraw_keeps_the_marker";
    let dir = replaced_withdrawal(
        name,
        "replaced-withdraw",
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLISHED_GENERATION", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_WITHDRAW", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
        ],
    );
    assert!(
        dir.join("head").is_file(),
        "the replacement removed the head"
    );
    assert!(
        dir.join("seal").is_file(),
        "the replacement removed the seal"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_restore_keeps_the_marker() {
    if preserve_child() {
        return;
    }
    let name = "converge::native_store::tests::install::a_replaced_restore_keeps_the_marker";
    let dir = replaced_withdrawal(
        name,
        "replaced-restore",
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLISHED_GENERATION", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_RESTORE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_LOCK_STAT", "1"),
        ],
    );
    assert!(!dir.join("head").exists(), "the withdrawn head remained");
    assert!(!dir.join("seal").exists(), "the withdrawn seal remained");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(
        ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve"),
        "rollback removed the ledger"
    );
    let _ = fs::remove_dir_all(dir);
}

fn role_child() -> bool {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some(role @ ("preserve" | "honest")) => {
            super::print_record(&crate::converge::run(role).expect(role));
            true
        }
        Some(other) => panic!("unexpected child {other}"),
        None => false,
    }
}

#[test]
fn a_replaced_install_keeps_the_marker_when_later_stats_fail() {
    if preserve_child() {
        return;
    }
    let name = "converge::native_store::tests::install::a_replaced_install_keeps_the_marker_when_later_stats_fail";
    let dir = replaced_withdrawal(
        name,
        "replaced-install-stat",
        &[
            ("SIM_WORLD_NATIVE_DETACH_AFTER_LINE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_REPLACE", "1"),
        ],
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_recover_stays_when_later_stats_fail() {
    if role_child() {
        return;
    }
    let name =
        "converge::native_store::tests::install::a_replaced_recover_stays_when_later_stats_fail";
    let dir = super::scratch("recover-later-stat");
    let first = super::fact(&super::spawn(&dir, "honest", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_PRIOR_CREATE", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_RECOVER", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_REPLACE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("converge-preserve").is_file(), "marker removed");
    assert_ne!(
        fs::read(dir.join("ledger")).expect("ledger"),
        fs::read(dir.join("ledger.bak")).expect("backup")
    );
    assert!(!dir.join("head").exists(), "head remained");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_receipt_copy_keeps_the_marker_when_later_stats_fail() {
    if role_child() {
        return;
    }
    let name = "converge::native_store::tests::install::a_replaced_receipt_copy_keeps_the_marker_when_later_stats_fail";
    let dir = super::scratch("receipt-later-stat");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    for pair in [
        ("ledger", "ledger.bak"),
        ("head", "head.bak"),
        ("seal", "seal.bak"),
    ] {
        if !dir.join(pair.1).exists() {
            fs::copy(dir.join(pair.0), dir.join(pair.1)).expect(pair.1);
            fs::set_permissions(dir.join(pair.1), fs::Permissions::from_mode(0o600)).expect("mode");
        }
    }
    let seal = dir.join("seal");
    let mut bytes = fs::read(&seal).expect("seal");
    bytes[7] ^= 1;
    fs::write(&seal, bytes).expect("plant");
    fs::set_permissions(&seal, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_REPLACE_BEFORE_SEAL_COPY", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LOCK_STAT_AFTER_REPLACE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("converge-honest").is_file(), "marker removed");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_parent_relative_root_is_not_a_scoped_commit() {
    const CHANGE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("write") => {
            super::print_record(
                &crate::deliver::command(&["native".to_owned(), CHANGE.to_owned()]).expect("write"),
            );
            return;
        }
        Some("read") => {
            super::print_record(
                &crate::deliver::command(&["native-fixed".to_owned(), CHANGE.to_owned()])
                    .expect("read"),
            );
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::install::a_parent_relative_root_is_not_a_scoped_commit";
    let parent = super::scratch("parent-rel");
    let work = parent.join("work");
    fs::create_dir(&work).expect("work");
    let wrote = super::fact(&super::spawn_rel(&work, "../state", "write", name));
    assert_eq!(super::value(&wrote, "tag"), "world/deliver-gap-v1");
    assert_eq!(super::value(&wrote, "reason"), "native-unretained");
    assert!(
        !parent.join("state").exists(),
        "the writer created ../state"
    );
    let read = super::fact(&super::spawn_rel(&work, "../state", "read", name));
    assert_eq!(super::value(&read, "tag"), "world/deliver-gap-v1");
    assert_eq!(super::value(&read, "reason"), "native-uncommitted");
    assert!(
        !parent.join("state").exists(),
        "the reader created ../state"
    );
    let dotted = std::path::PathBuf::from(format!("{}/work/../state", parent.display()));
    let dotted_write = super::fact(&super::spawn(&dotted, "write", name));
    assert_eq!(super::value(&dotted_write, "reason"), "native-unretained");
    let dotted_read = super::fact(&super::spawn(&dotted, "read", name));
    assert_eq!(super::value(&dotted_read, "reason"), "native-uncommitted");
    assert!(
        !parent.join("state").exists(),
        "a dotted absolute root was created"
    );
    let _ = fs::remove_dir_all(parent);
}

#[test]
fn a_missing_head_syncs_before_rollback() {
    if role_child() {
        return;
    }
    let name = "converge::native_store::tests::install::a_missing_head_syncs_before_rollback";
    let dir = super::scratch("absent-head-sync");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    super::write_private(&dir.join("converge-honest"));
    let prior = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_DROP_HEAD_BEFORE_STANDING", "1"),
            ("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("withdraw-synced").is_file(),
        "the directory sync did not run before rollback"
    );
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), prior);
    assert!(
        dir.join("converge-honest").is_file(),
        "marker cleanup removed the committed marker"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_head_does_not_sync_or_roll_back() {
    if role_child() {
        return;
    }
    let name =
        "converge::native_store::tests::install::an_unreadable_head_does_not_sync_or_roll_back";
    let dir = super::scratch("unreadable-head");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    super::write_private(&dir.join("converge-honest"));
    let prior = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_DROP_HEAD_BEFORE_STANDING", "1"),
            ("SIM_WORLD_NATIVE_UNREADABLE_HEAD", "1"),
            ("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("withdraw-synced").exists(),
        "an unreadable head stat synced the removal"
    );
    assert_ne!(
        fs::read(dir.join("ledger")).expect("ledger"),
        prior,
        "an unreadable head stat rolled the ledger back"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_released_absent_head_syncs_before_rollback() {
    if role_child() {
        return;
    }
    let name =
        "converge::native_store::tests::install::a_released_absent_head_syncs_before_rollback";
    let dir = super::scratch("released-absent-head");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    super::write_private(&dir.join("converge-honest"));
    let prior = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_POST_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_DROP_HEAD_BEFORE_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("withdraw-synced").is_file(),
        "release skipped the directory sync"
    );
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), prior);
    assert!(
        dir.join("converge-honest").is_file(),
        "marker cleanup removed the committed marker"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_released_head_does_not_roll_back() {
    if role_child() {
        return;
    }
    let name =
        "converge::native_store::tests::install::an_unreadable_released_head_does_not_roll_back";
    let dir = super::scratch("released-unreadable-head");
    let first = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&first, "tag"), "world/converge-v1");
    super::write_private(&dir.join("converge-honest"));
    let prior = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_POST_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_DROP_HEAD_BEFORE_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_UNREADABLE_HEAD", "1"),
            ("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("withdraw-synced").exists(),
        "an unreadable head stat synced the removal"
    );
    assert_ne!(
        fs::read(dir.join("ledger")).expect("ledger"),
        prior,
        "an unreadable head stat rolled the ledger back"
    );
    assert!(
        dir.join("converge-honest").is_file(),
        "marker cleanup removed the committed marker"
    );
    let _ = fs::remove_dir_all(dir);
}
