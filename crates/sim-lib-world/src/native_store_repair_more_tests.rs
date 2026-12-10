// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[test]
fn a_failed_second_view_does_not_finish_the_repair() {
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
    let name = "converge::native_store::tests::repair_more::a_failed_second_view_does_not_finish_the_repair";
    second_generation(name);
    second_lock(name);
    reused_done(name);
    dropped_primary(name);
    restored_open(name);
    journal_recovered(name);
    journal_late(name);
}

fn second_generation(name: &str) {
    let dir = super::scratch("second-generation");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SECOND_GENERATION", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("deliver-native").exists(), "the marker stayed");
    assert!(
        !read_repair(&dir).starts_with(b"done "),
        "done was published"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn second_lock(name: &str) {
    let dir = super::scratch("second-lock");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SECOND_LOCK_HOLD", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("deliver-native").exists(), "the marker stayed");
    assert!(
        !read_repair(&dir).starts_with(b"done "),
        "done was published"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn reused_done(name: &str) {
    let dir = super::scratch("reused-done");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(read_repair(&dir).starts_with(b"done "));
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_PARENT_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "the old done covered the new marker"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn dropped_primary(name: &str) {
    let dir = super::scratch("drop-primary");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_DROP_PRIMARY", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "done without receipts"
    );
    assert!(!dir.join("head").exists(), "the head remained");
    assert!(!dir.join("seal").exists(), "the seal remained");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn restored_open(name: &str) {
    let dir = super::scratch("restore-open");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REWRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REOPEN", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_RESTORE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let record = read_repair(&dir);
    assert!(
        record.starts_with(b"done "),
        "restore cleanup hid the failed ack: {record:?}"
    );
    assert!(hold_exists(&dir), "the original hold was removed");
    assert!(dir.join("head").exists(), "the head was removed");
    assert!(dir.join("seal").exists(), "the seal was removed");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    assert_eq!(
        read_repair(&dir),
        record,
        "the fresh read rewrote the repair"
    );
    let _ = fs::remove_dir_all(dir);
}

fn journal_recovered(name: &str) {
    let dir = super::scratch("journal-recovered");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    let committed = read_repair(&dir);
    assert!(committed.starts_with(b"done "), "repair did not finish");
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let gap = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&gap, "reason"), "native-uncommitted");
    let again = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&again, "noop"), "false");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "noop"), "true");
    assert!(!hold_exists(&dir), "the recovery hold remained");
    let _ = fs::remove_dir_all(dir);
}

fn journal_late(name: &str) {
    let dir = super::scratch("journal-late");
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
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::value(&later, "reason"),
        "native-uncommitted",
        "a failed recreation borrowed the prior repair"
    );
    let recovered = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&recovered, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn deliver(dir: &Path, name: &str) {
    let first = super::fact(&super::spawn(dir, "native", name));
    assert_eq!(super::value(&first, "noop"), "false");
}

fn read_repair(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("repair-deliver-native")).unwrap_or_default()
}

fn marker_id(bytes: &[u8]) -> Option<&[u8]> {
    bytes
        .strip_prefix(b"open ")
        .or_else(|| bytes.strip_prefix(b"done "))
        .and_then(|rest| rest.strip_suffix(b"\n"))
}

fn hold_exists(dir: &Path) -> bool {
    dir.join("repair-deliver-native.hold").exists()
}

#[test]
fn a_failed_release_is_not_fresh_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("scoped") => {
            let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").expect("change");
            super::print_record(
                &crate::deliver::command(&["native".to_owned(), change]).expect("scoped"),
            );
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::repair_more::a_failed_release_is_not_fresh_zero_work";
    hold_release_keeps_done(name);
    unreadable_done_keeps_the_hold(name);
    hold_relink_reopens(name);
    hold_path_reopen_keeps_open(name);
    hold_kept_open_leaves_the_hold(name);
    empty_law_records_open(name);
    done_identity_rewrites_open(name);
    done_sync_rewrites_open(name);
    open_fallback_keeps_the_record(name);
    held_id_stays_reserved(name);
    sealed_law_writes_open(name);
    empty_done_marker_stays(name);
    withdrawn_primary_is_not_success(name);
}

fn hold_release_keeps_done(name: &str) {
    let dir = super::scratch("hold-release");
    repaired(&dir, name);
    fs::remove_dir_all(dir.join("caller")).expect("journal");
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
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let recovered = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&recovered, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    assert!(!hold_exists(&dir), "the finished hold remained");
    let _ = fs::remove_dir_all(dir);
}

fn unreadable_done_keeps_the_hold(name: &str) {
    let dir = super::scratch("held-done-read");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let opened = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&opened, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "finish sync removed the open record"
    );
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HELD_DONE_READ", "1"),
        ],
    ));
    assert_eq!(
        super::value(&failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    assert_ne!(super::value(&failed, "noop"), "true", "{failed}");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "an unreadable done was replaced: {:?}",
        read_repair(&dir)
    );
    assert!(hold_exists(&dir), "the relinked hold was dropped");
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn hold_relink_reopens(name: &str) {
    let dir = super::scratch("hold-relink");
    repaired(&dir, name);
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("repair-deliver-native").is_file(),
        "the failed release removed the record"
    );
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a visible done survived the failed release"
    );
    assert!(!hold_exists(&dir), "a failed relink left a hold");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let recovered = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&recovered, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn held_id_stays_reserved(name: &str) {
    let dir = super::scratch("held-id");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let opened = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&opened, "reason"), "native-unretained");
    assert!(read_repair(&dir).starts_with(b"open "));
    let moved = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&moved, "reason"), "native-unretained");
    let hold = fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default();
    assert!(hold.starts_with(b"done "), "held done lost: {hold:?}");
    let repair = read_repair(&dir);
    assert_ne!(
        marker_id(&repair),
        marker_id(&hold),
        "close_repair reused the held id: repair={repair:?} hold={hold:?}"
    );
    let retry = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REWRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REOPEN", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
        ],
    ));
    assert_eq!(super::value(&retry, "reason"), "native-unretained");
    let after = read_repair(&dir);
    let held = fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default();
    assert!(
        !after.starts_with(b"done ") || held.starts_with(b"done "),
        "an unheld done survived: after={after:?} hold={held:?}"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn open_fallback_keeps_the_record(name: &str) {
    let dir = super::scratch("open-fallback");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PIN_BEFORE_DONE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_OPEN_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        dir.join("repair-deliver-native").is_file(),
        "the open fallback removed the record"
    );
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "the failed publication left no open record"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let recovered = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&recovered, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn sealed_law_writes_open(name: &str) {
    let dir = super::scratch("sealed-law");
    deliver(&dir, name);
    assert!(read_repair(&dir).starts_with(b"done "));
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "the retry replaced the marker with no repair"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let recovered = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&recovered, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn empty_done_marker_stays(name: &str) {
    let dir = super::scratch("empty-done");
    repaired(&dir, name);
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let marker = dir.join("deliver-native");
    fs::write(&marker, b"").expect("empty");
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("kept"), b"");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "the empty marker opened a repair"
    );
    let again = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&again, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("kept"), b"");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "the next call adopted the empty marker"
    );
    let _ = fs::remove_dir_all(dir);
}

fn withdrawn_primary_is_not_success(name: &str) {
    let dir = super::scratch("withdrawn-primary");
    deliver(&dir, name);
    let receipt = read_repair(&dir);
    assert!(receipt.starts_with(b"done "));
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_DROP_PRIMARY", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "the head remained");
    assert!(!dir.join("seal").exists(), "the seal remained");
    assert_eq!(read_repair(&dir), receipt);
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
    withdrawn_done_primary(name);
}

fn withdrawn_done_primary(name: &str) {
    let dir = super::scratch("withdrawn-done");
    repaired(&dir, name);
    let record = read_repair(&dir);
    assert!(record.starts_with(b"done "), "the repair did not finish");
    let earned = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&earned, "noop"), "true");
    assert_eq!(read_repair(&dir), record, "the fresh read rewrote the done");
    let again = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&again, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&again, "reason"), "-");
    assert_eq!(read_repair(&dir), record, "a later writer rewrote the done");
    let still = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&still, "noop"), "true");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_DROP_PRIMARY", "1")],
    ));
    assert_eq!(super::value(&failed, "tag"), "world/deliver-gap-v1");
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists(), "the head remained");
    assert!(!dir.join("seal").exists(), "the seal remained");
    assert_eq!(read_repair(&dir), record, "the withdrawal rewrote the done");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn hold_path_reopen_keeps_open(name: &str) {
    let dir = super::scratch("hold-path");
    repaired(&dir, name);
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a failed pathname reopen left done visible"
    );
    assert!(!hold_exists(&dir), "a failed relink left a hold");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn hold_kept_open_leaves_the_hold(name: &str) {
    let dir = super::scratch("hold-kept");
    repaired(&dir, name);
    let record = read_repair(&dir);
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_KEPT_OPEN", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(read_repair(&dir), record, "a failed open rewrote done");
    assert!(hold_exists(&dir), "a failed open removed the hold");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn empty_law_records_open(name: &str) {
    let dir = super::scratch("empty-law");
    deliver(&dir, name);
    fs::remove_file(dir.join("seal")).expect("seal");
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let change = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let scoped = super::fact(&super::spawn_env(
        &dir,
        "scoped",
        name,
        &[("SIM_WORLD_NATIVE_CHANGE", change)],
    ));
    assert_eq!(super::value(&scoped, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&scoped, "noop"), "false");
    let parent = dir.join("caller/deliver/native");
    assert!(
        parent.is_dir(),
        "scoped delivery recreated the law directory"
    );
    assert!(
        parent.join(change).is_dir(),
        "scoped delivery left no change journal"
    );
    assert!(
        !dir.join("seal").exists(),
        "scoped delivery restored the seal"
    );
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "an empty law journal published without an open record"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn done_identity_rewrites_open(name: &str) {
    let dir = super::scratch("done-identity");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_SAME_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_RESTORE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REOPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a failed done identity check left done visible"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn done_sync_rewrites_open(name: &str) {
    let dir = super::scratch("done-sync-open");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_RESTORE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REOPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a failed done directory sync left done visible"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn repaired(dir: &Path, name: &str) {
    deliver(dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        read_repair(dir).starts_with(b"done "),
        "repair did not finish"
    );
}
