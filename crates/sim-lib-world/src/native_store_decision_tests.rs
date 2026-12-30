// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};
#[path = "native_store_cleanup_read_tests.rs"]
mod cleanup_read;
#[path = "native_store_cleanup_source_tests.rs"]
mod cleanup_source;
#[path = "native_store_deciding_io_tests.rs"]
mod deciding_io;
#[path = "native_store_missing_ledger_tests.rs"]
mod missing_ledger;
#[path = "native_store_switch_tests_r28.rs"]
mod switch;
#[path = "native_store_writer_cleanup_tests.rs"]
mod writer_cleanup;
#[test]
fn a_fresh_reader_uses_the_synced_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("admit") => {
            super::print_record(&crate::recover::run("admit").expect("admit"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::decision::a_fresh_reader_uses_the_synced_head";
    failed_precommit_across_restart(name);
    readable_commit_survives_cooperating_retry(name);
    receipt_reopen_does_not_fail_delivery(name);
    lost_ack_reads_the_original_decision(name);
    missing_seal_is_not_a_first_install(name);
    missing_head_is_not_a_first_install(name);
    failed_open_sync_keeps_the_readable_commit(name);
    reused_open_is_not_removed(name);
    leftover_hold_is_not_zero_work(name);
    backup_head_is_not_zero_work(name);
    head_before_seal_keeps_the_delivery(name);
    seal_space_keeps_the_delivery(name);
    unreadable_seal_is_not_zero_work(name);
    leftover_hold_blocks_the_next_writer(name);
    a_failed_hold_does_not_settle_an_older_done(name);
    an_orphaned_hold_does_not_reuse_its_id(name);
    cleanup_ledger_miss_keeps_the_readable_commit(name);
    missed_first_read_does_not_finish(name);
    unreadable_primary_keeps_open(name);
}

fn missing_head_is_not_a_first_install(name: &str) {
    let dir = super::scratch("decision-missing-head");
    deliver(&dir, name);
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    fs::remove_file(dir.join("head")).expect("head");
    let aside = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&aside, "reason"), "native-uncommitted");
    assert_ne!(super::value(&aside, "noop"), "true");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a missing head published without an open repair"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn missing_seal_is_not_a_first_install(name: &str) {
    let dir = super::scratch("decision-missing-seal");
    deliver(&dir, name);
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    fs::remove_file(dir.join("seal")).expect("seal");
    let aside = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&aside, "reason"), "native-uncommitted");
    assert_ne!(super::value(&aside, "noop"), "true");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a missing seal published without an open repair"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn failed_precommit_across_restart(name: &str) {
    let dir = super::scratch("decision-precommit");
    deliver(&dir, name);
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let lock = dir.join(".lock");
    fs::write(&lock, b"damaged\n").expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a generation change published without an open repair"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn readable_commit_survives_cooperating_retry(name: &str) {
    let dir = super::scratch("decision-cooperate");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    let receipt = read_repair(&dir);
    assert!(receipt.starts_with(b"done "));
    let stopped = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "preserve")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH", "1")
        .output()
        .expect("interrupted preserve");
    assert_eq!(stopped.status.code(), Some(91));
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    let readable = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&readable, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&readable, "noop"), "true");
    for _ in 0..2 {
        let _retried = super::fact(&super::spawn(&dir, "native", name));
        assert_eq!(
            read_repair(&dir),
            receipt,
            "an unchanged retry altered the receipt"
        );
        assert_eq!(snapshot(&dir), committed, "a retry replaced the generation");
        let still = super::fact(&super::spawn(&dir, "fixed", name));
        assert_eq!(super::value(&still, "tag"), "world/deliver-v1");
        assert_eq!(super::value(&still, "noop"), "true");
    }
    let _ = fs::remove_dir_all(dir);
}

fn receipt_reopen_does_not_fail_delivery(name: &str) {
    let dir = super::scratch("decision-reopen");
    let delivered = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_RECEIPT_REOPEN", "1")],
    ));
    assert_eq!(super::value(&delivered, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&delivered, "noop"), "false");
    assert!(dir.join("head").is_file(), "delivery removed the head");
    assert!(dir.join("seal").is_file(), "delivery removed the seal");
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn lost_ack_reads_the_original_decision(name: &str) {
    let dir = super::scratch("decision-ack");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    let prior = read_repair(&dir);
    assert!(prior.starts_with(b"done "), "repair did not finish");
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_KEPT_READ", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let id = &prior[b"done ".len()..];
    let mut expected = b"open ".to_vec();
    expected.extend_from_slice(id);
    assert_eq!(
        read_repair(&dir),
        expected,
        "a lost acknowledgement ignored the original done id"
    );
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "a failed relink left a hold"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn failed_open_sync_keeps_the_readable_commit(name: &str) {
    let dir = super::scratch("decision-open-sync");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    interrupt(&dir, name);
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    let readable = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&readable, "noop"), "true");
    let attempted = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_OPEN_DIR_SYNC", "1")],
    ));
    let reason = super::value(&attempted, "reason");
    assert!(
        reason == "-" || reason == "native-unretained",
        "open sync changed the delivery: {attempted}"
    );
    assert!(
        !read_repair(&dir).starts_with(b"open "),
        "a failed open sync left its record over the readable commit"
    );
    assert_eq!(
        snapshot(&dir),
        committed,
        "the retry replaced the generation"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn reused_open_is_not_removed(name: &str) {
    let dir = super::scratch("decision-reused-open");
    deliver(&dir, name);
    interrupt(&dir, name);
    let repair = dir.join("repair-deliver-native");
    fs::write(&repair, b"open 4\n").expect("open");
    fs::set_permissions(&repair, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_REPAIR_READ", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(
        fs::read(&repair).expect("kept"),
        b"open 4\n",
        "a reused open was removed"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn leftover_hold_is_not_zero_work(name: &str) {
    let dir = super::scratch("decision-hold");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "the failed release rewrote the record"
    );
    assert!(hold_exists(&dir), "the hold was not put back");
    interrupt(&dir, name);
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    assert!(
        hold_exists(&dir),
        "the interrupted preserve removed the hold"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn backup_head_is_not_zero_work(name: &str) {
    let dir = super::scratch("decision-backup-head");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    let preserved = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "preserve")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .output()
        .expect("preserve");
    assert!(
        preserved.status.success(),
        "preserve failed\n{}{}",
        String::from_utf8_lossy(&preserved.stdout),
        String::from_utf8_lossy(&preserved.stderr)
    );
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    fs::copy(dir.join("head"), dir.join("head.bak")).expect("backup head");
    fs::remove_file(dir.join("head")).expect("head");
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn head_before_seal_keeps_the_delivery(name: &str) {
    let dir = super::scratch("decision-before-seal");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    let stopped = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "preserve")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH", "1")
        .output()
        .expect("interrupted preserve");
    assert_eq!(stopped.status.code(), Some(91));
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn seal_space_keeps_the_delivery(name: &str) {
    let dir = super::scratch("decision-seal-space");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    let preserved = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_OPEN_LINKED_ABSENT", "1")],
    ));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn unreadable_seal_is_not_zero_work(name: &str) {
    let dir = super::scratch("decision-unreadable-seal");
    deliver(&dir, name);
    let stopped = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "preserve")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH", "1")
        .output()
        .expect("interrupted preserve");
    assert_eq!(stopped.status.code(), Some(91));
    fs::remove_file(dir.join("ledger")).expect("ledger");
    let seal = dir.join("seal");
    fs::set_permissions(&seal, fs::Permissions::from_mode(0o000)).expect("mode");
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::set_permissions(&seal, fs::Permissions::from_mode(0o600));
    let _ = fs::remove_dir_all(dir);
}

fn a_failed_hold_does_not_settle_an_older_done(name: &str) {
    let dir = super::scratch("decision-older-done");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "the failed release rewrote the record"
    );
    assert!(hold_exists(&dir), "the hold was not put back");
    let _ = fs::remove_file(dir.join("deliver-native"));
    let opened = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_KEPT_OPEN", "1")],
    ));
    assert_ne!(
        super::value(&opened, "noop"),
        "true",
        "the next attempt reported zero work: {opened}"
    );
    let during = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&during, "reason"), "native-uncommitted");
    assert_ne!(super::value(&during, "noop"), "true", "{during}");
    let retry = super::fact(&super::spawn(&dir, "native", name));
    assert_ne!(
        super::value(&retry, "noop"),
        "true",
        "the intact retry reported zero work: {retry}"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(
        super::value(&fresh, "noop"),
        "true",
        "an older done settled: {fresh} repair {:?}",
        read_repair(&dir)
    );
    let _ = fs::remove_dir_all(dir);
}

fn leftover_hold_blocks_the_next_writer(name: &str) {
    let dir = super::scratch("decision-hold-writer");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(hold_exists(&dir), "the hold was not put back");
    interrupt(&dir, name);
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    assert!(
        hold_exists(&dir),
        "the interrupted preserve removed the hold"
    );
    let admitted = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "admit")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .output()
        .expect("admit");
    assert!(
        admitted.status.success(),
        "admit failed\n{}{}",
        String::from_utf8_lossy(&admitted.stdout),
        String::from_utf8_lossy(&admitted.stderr)
    );
    assert_eq!(snapshot(&dir), committed, "admit replaced the generation");
    assert!(hold_exists(&dir), "admit removed the hold");
    let written = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(
        snapshot(&dir),
        committed,
        "the writer replaced the generation"
    );
    if hold_exists(&dir) {
        assert_ne!(super::value(&written, "tag"), "world/deliver-v1");
        let fresh = super::fact(&super::spawn(&dir, "fixed", name));
        assert_ne!(super::value(&fresh, "noop"), "true");
    }
    let _ = fs::remove_dir_all(dir);
}

fn cleanup_ledger_miss_keeps_the_readable_commit(name: &str) {
    let dir = super::scratch("decision-cleanup-ledger");
    deliver(&dir, name);
    interrupt(&dir, name);
    let readable = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&readable, "noop"), "true");
    let _failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_CLEANUP_LEDGER", "1")],
    ));
    assert!(
        !read_repair(&dir).starts_with(b"open "),
        "a primary ledger miss left open over the committed delivery"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn missed_first_read_does_not_finish(name: &str) {
    let dir = super::scratch("decision-missed-read");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "finish sync removed the open record"
    );
    let missed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_REPAIR_READ", "1")],
    ));
    assert_eq!(super::value(&missed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a missed first read wrote done"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn unreadable_primary_keeps_open(name: &str) {
    let dir = super::scratch("decision-sealed-cleanup");
    deliver(&dir, name);
    let marker = dir.join("deliver-native");
    fs::write(&marker, b"foreign-marker\n").expect("marker");
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_RECEIPT_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "cleanup removed open while the primary seal was unreadable"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn an_orphaned_hold_does_not_reuse_its_id(name: &str) {
    let dir = super::scratch("decision-orphaned-id");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let released = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1")],
    ));
    assert_eq!(super::value(&released, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "the failed release removed the done"
    );
    assert!(hold_exists(&dir), "the failed release removed the hold");
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let dropped = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_OPEN_DIR_SYNC", "1")],
    ));
    assert_ne!(super::value(&dropped, "noop"), "true", "{dropped}");
    assert!(
        !read_repair(&dir).starts_with(b"open "),
        "the unsynced open stayed visible"
    );
    assert!(hold_exists(&dir), "dropping the open consumed the hold");
    fs::remove_file(dir.join("deliver-native")).ok();
    let unread = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_ID_READ", "1")],
    ));
    assert_ne!(super::value(&unread, "noop"), "true", "{unread}");
    assert!(hold_exists(&dir), "a failed hold read consumed the hold");
    let during_read = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&during_read, "noop"), "true", "{during_read}");
    fs::remove_file(dir.join("deliver-native")).ok();
    let reused = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_KEPT_OPEN", "1")],
    ));
    assert_ne!(
        super::value(&reused, "noop"),
        "true",
        "the reused id reported zero work: {reused}"
    );
    let during = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&during, "reason"), "native-uncommitted");
    assert_ne!(super::value(&during, "noop"), "true", "{during}");
    let retry = super::fact(&super::spawn(&dir, "native", name));
    assert_ne!(
        super::value(&retry, "noop"),
        "true",
        "the intact retry reported zero work: {retry}"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(
        super::value(&fresh, "noop"),
        "true",
        "an older held id settled: {fresh} repair {:?}",
        read_repair(&dir)
    );
    let _ = fs::remove_dir_all(dir);
}

fn hold_exists(dir: &Path) -> bool {
    dir.join("repair-deliver-native.hold").is_file()
}

fn interrupt(dir: &Path, name: &str) {
    let stopped = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "preserve")
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH", "1")
        .output()
        .expect("interrupted preserve");
    assert_eq!(stopped.status.code(), Some(91));
}

fn deliver(dir: &Path, name: &str) {
    let first = super::fact(&super::spawn(dir, "native", name));
    assert_eq!(super::value(&first, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&first, "noop"), "false");
}

fn read_repair(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("repair-deliver-native")).unwrap_or_default()
}

fn snapshot(dir: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (
        fs::read(dir.join("ledger")).unwrap_or_default(),
        fs::read(dir.join("head")).unwrap_or_default(),
        fs::read(dir.join("seal")).unwrap_or_default(),
    )
}
