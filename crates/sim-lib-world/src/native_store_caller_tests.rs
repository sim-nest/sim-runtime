// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

#[test]
fn a_lock_read_error_does_not_unlink_a_ready_lock() {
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
    let name =
        "converge::native_store::tests::caller::a_lock_read_error_does_not_unlink_a_ready_lock";
    let dir = super::scratch("lock-read");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let lock = fs::read(dir.join(".lock")).expect("lock");
    let inode = fs::metadata(dir.join(".lock")).expect("lock").ino();
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_LOCK_READ", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join(".lock")).expect("lock"), lock);
    assert_eq!(fs::metadata(dir.join(".lock")).expect("lock").ino(), inode);
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_lock_after_flock_is_kept() {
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
    let name = "converge::native_store::tests::caller::a_replaced_lock_after_flock_is_kept";
    let dir = super::scratch("replace-lock");
    let empty = dir.join(".lock");
    fs::write(&empty, b"").expect("empty");
    fs::set_permissions(&empty, fs::Permissions::from_mode(0o600)).expect("mode");
    let preserved = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_REPLACE_LOCK_AFTER_FLOCK", "1")],
    ));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let mut expected = vec![b'e'; 64];
    expected.push(b'\n');
    assert_eq!(fs::read(dir.join(".lock")).expect("lock"), expected);
    assert!(contains(
        &fs::read(dir.join("ledger")).expect("ledger"),
        &expected[..64]
    ));
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_missing_primary_head_is_not_writer_success() {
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
    let name =
        "converge::native_store::tests::caller::a_missing_primary_head_is_not_writer_success";
    let dir = super::scratch("missing-head");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    copy_private(&dir, "ledger", "ledger.bak");
    copy_private(&dir, "head", "head.bak");
    copy_private(&dir, "seal", "seal.bak");
    let saved = fs::read(dir.join("ledger.bak")).expect("copy");
    fs::remove_file(dir.join("head")).expect("head");
    let retained = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&retained, "tag"), "world/converge-v1");
    assert_eq!(super::value(&retained, "case"), "preserve");
    assert_eq!(super::value(&retained, "invokes"), "0");
    assert!(!dir.join("head").exists());
    fs::remove_dir_all(dir.join("caller").join("converge").join("preserve")).expect("journal");
    let retried = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&retried, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "tag"), "world/converge-gap-v1");
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_generation_read_failure_keeps_the_sealed_law() {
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
    let name =
        "converge::native_store::tests::caller::a_generation_read_failure_keeps_the_sealed_law";
    let dir = super::scratch("generation-match");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_GENERATION_MATCH", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    assert!(contains(&ledger, b"converge-preserve"));
    assert!(!contains(&ledger, b"converge-honest"));
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_head_sync_keeps_the_entry_publication_id() {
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
    let name =
        "converge::native_store::tests::caller::a_failed_head_sync_keeps_the_entry_publication_id";
    let dir = super::scratch("entry-id");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let saved = fs::read(dir.join("ledger")).expect("ledger");
    copy_private(&dir, "ledger", "ledger.bak");
    copy_private(&dir, "head", "head.bak");
    copy_private(&dir, "seal", "seal.bak");
    let mut interrupted = saved.clone();
    interrupted[4] = if interrupted[4] == b'a' { b'b' } else { b'a' };
    fs::write(dir.join("ledger"), &interrupted).expect("plant");
    fs::set_permissions(dir.join("ledger"), fs::Permissions::from_mode(0o600)).expect("mode");
    fs::remove_file(dir.join("seal")).expect("unseal");
    fs::remove_file(dir.join("head")).expect("head");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("ledger")).expect("entry"), interrupted);
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    assert!(!contains(&interrupted, b"converge-honest"));
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_receipt_sync_failure_is_not_writer_success() {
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
    let name =
        "converge::native_store::tests::caller::a_receipt_sync_failure_is_not_writer_success";
    let dir = super::scratch("receipt-sync");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let retried = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_RECEIPT_SYNC", "1")],
    ));
    assert_eq!(super::value(&retried, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cleanup_after_the_lock_detaches_leaves_the_head() {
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
    let name =
        "converge::native_store::tests::caller::cleanup_after_the_lock_detaches_leaves_the_head";
    let dir = super::scratch("detach-head");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let saved = fs::read(dir.join("ledger")).expect("ledger");
    let seal = fs::read(dir.join("seal")).expect("seal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_AFTER_HEAD", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists());
    assert_eq!(fs::read(dir.join("seal")).expect("seal"), seal);
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_published_ledger_read_error_keeps_the_primary_bytes() {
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
    let name = "converge::native_store::tests::caller::a_published_ledger_read_error_keeps_the_primary_bytes";
    let dir = super::scratch("published-read");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let saved = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_PUBLISHED_LEDGER", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    assert!(contains(&ledger, b"converge-honest"));
    assert_ne!(ledger, saved);
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_lock_sync_is_not_durable_success() {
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
    let name = "converge::native_store::tests::caller::a_failed_lock_sync_is_not_durable_success";
    let dir = super::scratch("lock-sync");
    let empty = dir.join(".lock");
    fs::write(&empty, b"").expect("empty");
    fs::set_permissions(&empty, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_LOCK_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let mut ready = vec![b'a'; 64];
    ready.push(b'\n');
    fs::write(&empty, &ready).expect("ready");
    fs::set_permissions(&empty, fs::Permissions::from_mode(0o600)).expect("mode");
    let still = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_LOCK_SYNC", "1")],
    ));
    assert_eq!(super::value(&still, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert_eq!(fs::read(&empty).expect("lock"), ready);
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_seal_stays_when_the_lock_detaches_during_sync() {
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
    let name =
        "converge::native_store::tests::caller::a_seal_stays_when_the_lock_detaches_during_sync";
    let dir = super::scratch("seal-detach");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let saved = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_DURING_SEAL_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("seal").exists());
    assert!(dir.join("head").exists());
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_second_lock_sync_failure_is_not_publication() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::caller::a_second_lock_sync_failure_is_not_publication";
    let dir = super::scratch("second-sync");
    let lock = dir.join(".lock");
    let mut ready = vec![b'd'; 64];
    ready.push(b'\n');
    fs::write(&lock, &ready).expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SECOND_LOCK_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    assert_eq!(fs::read(&lock).expect("lock"), ready);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_first_publication_is_not_zero_work() {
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
    let name = "converge::native_store::tests::caller::a_failed_first_publication_is_not_zero_work";
    let dir = super::scratch("first-pub");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_PUBLISHED_LEDGER", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(contains(
        &fs::read(dir.join("ledger")).expect("ledger"),
        b"converge-preserve"
    ));
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_ledger_read_after_restore_keeps_the_entry_id() {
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
        "converge::native_store::tests::caller::a_ledger_read_after_restore_keeps_the_entry_id";
    let dir = super::scratch("entry-read");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let saved = fs::read(dir.join("ledger")).expect("ledger");
    copy_private(&dir, "ledger", "ledger.bak");
    copy_private(&dir, "head", "head.bak");
    copy_private(&dir, "seal", "seal.bak");
    let mut interrupted = saved.clone();
    interrupted[4] = if interrupted[4] == b'a' { b'b' } else { b'a' };
    fs::write(dir.join("ledger"), &interrupted).expect("plant");
    fs::set_permissions(dir.join("ledger"), fs::Permissions::from_mode(0o600)).expect("mode");
    fs::remove_file(dir.join("seal")).expect("unseal");
    fs::remove_file(dir.join("head")).expect("head");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_LEDGER_AFTER_PUT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("ledger")).expect("entry"), interrupted);
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_seal_stays_when_the_lock_detaches_before_restore() {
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
    let name =
        "converge::native_store::tests::caller::a_seal_stays_when_the_lock_detaches_before_restore";
    let dir = super::scratch("seal-restore");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let seal = dir.join("seal");
    let inode = fs::metadata(&seal).expect("seal").ino();
    copy_private(&dir, "ledger", "ledger.bak");
    copy_private(&dir, "head", "head.bak");
    copy_private(&dir, "seal", "seal.bak");
    let mut bytes = fs::read(&seal).expect("seal");
    bytes[7] = if bytes[7] == b'a' { b'b' } else { b'a' };
    fs::write(&seal, &bytes).expect("plant");
    fs::set_permissions(&seal, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_DETACH_BEFORE_SEAL_RESTORE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::metadata(&seal).expect("seal").ino(), inode);
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_directory_stat_error_keeps_the_published_name() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::caller::a_directory_stat_error_keeps_the_published_name";
    let parent = super::scratch("dir-stat");
    let dir = parent.join("state");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_DIR_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("cooperator")).expect("kept"), b"kept\n");
    let _ = fs::remove_dir_all(parent);
}

#[test]
fn a_failed_withdrawal_is_not_zero_work() {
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
    let name = "converge::native_store::tests::caller::a_failed_withdrawal_is_not_zero_work";
    refused_seal(
        name,
        "gen-release",
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLISHED_GENERATION", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_UNLINK", "1"),
        ],
        true,
    );
    refused_seal(
        name,
        "lock-release",
        &[
            ("SIM_WORLD_NATIVE_FAIL_POST_SEAL_LOCK_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_UNLINK", "1"),
        ],
        true,
    );
    refused_seal(
        name,
        "truncate-release",
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_UNLINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_RECEIPT_TRUNCATE", "1"),
        ],
        false,
    );
    refused_marker(name);
}

fn refused_seal(name: &str, label: &str, env: &[(&str, &str)], emptied: bool) {
    let dir = super::scratch(label);
    let first = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&first, "noop"), "false", "{label}");
    fs::remove_file(dir.join("seal")).expect(label);
    let missed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::value(&missed, "reason"),
        "native-uncommitted",
        "{label}"
    );
    let failed = super::fact(&super::spawn_env(&dir, "native", name, env));
    assert_eq!(
        super::value(&failed, "reason"),
        "native-unretained",
        "{label}"
    );
    let seal = fs::read(dir.join("seal")).expect(label);
    if emptied {
        assert!(seal.is_empty(), "{label}");
    } else {
        assert!(seal.starts_with(b"void\n"), "{label}");
    }
    assert!(dir.join("caller/deliver/native").is_dir(), "{label}");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::value(&later, "reason"),
        "native-uncommitted",
        "{label}"
    );
    let _ = fs::remove_dir_all(dir);
}

fn refused_marker(name: &str) {
    let dir = super::scratch("marker-release");
    let first = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&first, "noop"), "false");
    let seal = fs::read(dir.join("seal")).expect("seal");
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let missed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&missed, "reason"), "native-uncommitted");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_MARKER_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_ne!(
        fs::read(dir.join("deliver-native")).expect("marker"),
        b"committed\n"
    );
    assert_eq!(fs::read(dir.join("seal")).expect("seal"), seal);
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn copy_private(dir: &std::path::Path, from: &str, to: &str) {
    let destination = dir.join(to);
    fs::copy(dir.join(from), &destination).expect("copy");
    fs::set_permissions(&destination, fs::Permissions::from_mode(0o600)).expect("mode");
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}
