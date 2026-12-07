// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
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

fn hold_exists(dir: &Path) -> bool {
    dir.join("repair-deliver-native.hold").exists()
}
