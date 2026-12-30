// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
#[path = "native_store_primary_head_tests.rs"]
mod primary_head;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn a_failed_journal_switch_retries_the_minted_generation() {
    if child_handled() {
        return;
    }
    let name = test_name("a_failed_journal_switch_retries_the_minted_generation");
    let dir = super::scratch("journal-switch");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    let lock = dir.join(".lock");
    fs::write(&lock, b"damaged\n").expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_JOURNAL_APPEND", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let cold = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&cold, "noop"), "true");
    let retried = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&retried, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&retried, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fixed, "noop"), "true");
    assert_eq!(super::value(&fixed, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_production_root_refuses_an_unverified_generation() {
    if child_handled() {
        return;
    }
    let name = test_name("a_production_root_refuses_an_unverified_generation");
    let home = super::scratch("production-home");
    let super::super::Place::Dir(root) =
        super::super::place_from(None, Some(home.as_os_str()), false)
    else {
        panic!("production root");
    };
    assert!(root.ends_with("sim/world-native"), "{}", root.display());
    let preserved = super::fact(&super::spawn(&root, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    assert!(super::super::verified_generation(&root, "deliver", "native").is_some());
    let side = super::scratch("unreadable-journal");
    fs::create_dir_all(side.join("caller").join("deliver")).expect("side");
    fs::write(side.join("caller").join("deliver").join("native"), b"file").expect("file");
    assert!(super::super::verified_generation(&side, "deliver", "native").is_none());
    let native = super::fact(&super::spawn(&root, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    let lock = root.join(".lock");
    fs::write(&lock, b"damaged\n").expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &root,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_JOURNAL_APPEND", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let missing = super::scratch("missing-override");
    let checked = super::spawn_env(
        &missing,
        "current",
        &name,
        &[("SIM_WORLD_RESOLVED_ROOT", root.to_str().expect("utf8"))],
    );
    assert!(checked.contains("GENERATION_CURRENT false"), "{checked}");
    let retried = super::fact(&super::spawn(&root, "native", &name));
    assert_eq!(super::value(&retried, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&retried, "noop"), "false");
    let fixed = super::fact(&super::spawn(&root, "fixed", &name));
    assert_eq!(super::value(&fixed, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fixed, "noop"), "true");
    assert_eq!(super::value(&fixed, "effects"), "0");
    let _ = fs::remove_dir_all(home);
    let _ = fs::remove_dir_all(side);
    let _ = fs::remove_dir_all(missing);
}

#[test]
fn an_unreadable_backup_does_not_open_over_a_recovered_delivery() {
    if child_handled() {
        return;
    }
    let name = test_name("an_unreadable_backup_does_not_open_over_a_recovered_delivery");
    let dir = super::scratch("unequal-backup");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    copy_backup(&dir);
    spoil_head(&dir);
    let ready = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&ready, "noop"), "true");
    assert_eq!(super::value(&ready, "effects"), "0");
    let repair = dir.join("repair-deliver-native");
    let missed = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_BACKUP_RECEIPT", "1")],
    ));
    let body = fs::read(&repair).unwrap_or_default();
    assert!(
        !body.starts_with(b"open"),
        "repair {}",
        String::from_utf8_lossy(&body)
    );
    assert_ne!(super::value(&missed, "noop"), "true");
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&again, "noop"), "true");
    assert_eq!(super::value(&again, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_staged_delivery_survives_a_preserve_backup() {
    if child_handled() {
        return;
    }
    let name = test_name("a_staged_delivery_survives_a_preserve_backup");
    let dir = super::scratch("staged-backup");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    copy_backup(&dir);
    fs::remove_file(dir.join("seal")).expect("seal");
    let ready = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&ready, "noop"), "true");
    assert_eq!(super::value(&ready, "effects"), "0");
    let repair = dir.join("repair-deliver-native");
    let retried = super::fact(&super::spawn(&dir, "native", &name));
    let body = fs::read(&repair).unwrap_or_default();
    assert!(
        !body.starts_with(b"open"),
        "repair {}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(
        super::value(&retried, "tag"),
        "world/deliver-v1",
        "body {} record {retried}",
        String::from_utf8_lossy(&body)
    );
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&again, "noop"), "true");
    assert_eq!(super::value(&again, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cooperating_writers_keep_the_finished_generation() {
    if child_handled() {
        return;
    }
    let name = test_name("cooperating_writers_keep_the_finished_generation");
    let dir = super::scratch("cooperate");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let paired = super::spawn_env(&dir, "pair", &name, &[("SIM_WORLD_NATIVE_COOPERATE", "1")]);
    let lines = native_lines(&paired);
    assert_eq!(lines.len(), 2, "{paired}");
    assert_eq!(super::value(&lines[0], "tag"), "world/deliver-v1");
    assert_eq!(super::value(&lines[0], "noop"), "false");
    assert_eq!(super::value(&lines[1], "tag"), "world/deliver-gap-v1");
    assert_eq!(super::value(&lines[1], "reason"), "native-unretained");
    let first = label(&paired, "COOPERATE_FIRST ");
    let second = label(&paired, "COOPERATE_SECOND ");
    assert_ne!(first, second);
    let journal = journal_bytes(&dir);
    assert!(
        journal
            .windows(first.len())
            .any(|window| window == first.as_bytes()),
        "journal missed {first}"
    );
    assert!(
        !journal
            .windows(second.len())
            .any(|window| window == second.as_bytes()),
        "journal kept {second}"
    );
    clear_cooperate(&dir);
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fixed, "noop"), "true");
    assert_eq!(super::value(&fixed, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_resolved_root_keeps_a_current_generation() {
    if child_handled() {
        return;
    }
    let name = test_name("a_resolved_root_keeps_a_current_generation");
    let home = super::scratch("generation-home");
    let super::super::Place::Dir(root) =
        super::super::place_from(None, Some(home.as_os_str()), false)
    else {
        panic!("production root");
    };
    let preserved = super::fact(&super::spawn(&root, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&root, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    let side = super::scratch("empty-override");
    fs::create_dir_all(&side).expect("side");
    fs::set_permissions(&side, fs::Permissions::from_mode(0o700)).expect("mode");
    let checked = super::spawn_env(
        &side,
        "current",
        &name,
        &[("SIM_WORLD_RESOLVED_ROOT", root.to_str().expect("utf8"))],
    );
    assert!(checked.contains("GENERATION_CURRENT true"), "{checked}");
    let _ = fs::remove_dir_all(home);
    let _ = fs::remove_dir_all(side);
}

#[test]
fn a_failed_finish_does_not_settle_removed_seals() {
    if child_handled() {
        return;
    }
    let name = test_name("a_failed_finish_does_not_settle_removed_seals");
    let dir = super::scratch("removed-seals");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    copy_backup(&dir);
    fs::remove_file(dir.join("seal")).expect("seal");
    fs::remove_file(dir.join("seal.bak")).expect("seal.bak");
    let cold = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&cold, "noop"), "true");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let repair = dir.join("repair-deliver-native");
    let body = fs::read(&repair).unwrap_or_default();
    assert!(
        body.starts_with(b"open"),
        "repair {}",
        String::from_utf8_lossy(&body)
    );
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&again, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_matching_seal_keeps_a_spoiled_head_readable() {
    if child_handled() {
        return;
    }
    let name = test_name("a_matching_seal_keeps_a_spoiled_head_readable");
    let dir = super::scratch("matching-seals");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    copy_backup(&dir);
    spoil_head(&dir);
    let ready = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&ready, "noop"), "true");
    assert_eq!(super::value(&ready, "effects"), "0");
    let repair = dir.join("repair-deliver-native");
    let retried = super::fact(&super::spawn(&dir, "native", &name));
    let body = fs::read(&repair).unwrap_or_default();
    assert!(
        !body.starts_with(b"open"),
        "repair {} record {retried}",
        String::from_utf8_lossy(&body)
    );
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&again, "noop"), "true");
    assert_eq!(super::value(&again, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_staged_file_keeps_the_generation() {
    if child_handled() {
        return;
    }
    let name = test_name("an_unreadable_staged_file_keeps_the_generation");
    let dir = super::scratch("staged-read");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    let before = journal_bytes(&dir);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_STAGED_READ", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(
        journal_bytes(&dir),
        before,
        "plain identity replaced the generation"
    );
    let cold = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&cold, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&cold, "noop"), "true");
    assert_eq!(super::value(&cold, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_matching_seal_does_not_open_over_a_plain_delivery() {
    if child_handled() {
        return;
    }
    let name = test_name("a_matching_seal_does_not_open_over_a_plain_delivery");
    let dir = super::scratch("plain-seals");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    copy_backup(&dir);
    spoil_head(&dir);
    let ready = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&ready, "noop"), "true");
    assert_eq!(super::value(&ready, "effects"), "0");
    let repair = dir.join("repair-deliver-native");
    let retried = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(
        super::value(&retried, "tag"),
        "world/deliver-v1",
        "{retried}"
    );
    assert_eq!(super::value(&retried, "noop"), "false", "{retried}");
    assert_eq!(super::value(&retried, "reason"), "-", "{retried}");
    let body = fs::read(&repair).unwrap_or_default();
    assert!(
        !body.starts_with(b"open"),
        "repair {} record {retried}",
        String::from_utf8_lossy(&body)
    );
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&again, "noop"), "true");
    assert_eq!(super::value(&again, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_missing_primary_head_is_not_a_finished_delivery() {
    if child_handled() {
        return;
    }
    let name = test_name("a_missing_primary_head_is_not_a_finished_delivery");
    let dir = super::scratch("missing-head");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    copy_backup(&dir);
    fs::remove_file(dir.join("head")).expect("head");
    let cold = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&cold, "noop"), "true");
    let retried = super::fact(&super::spawn(&dir, "native", &name));
    let succeeded = super::value(&retried, "tag") == "world/deliver-v1"
        && super::value(&retried, "reason") == "-";
    if succeeded {
        assert!(
            dir.join("head").is_file(),
            "success left the primary head missing: {retried}"
        );
    }
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    if succeeded {
        assert_eq!(super::value(&again, "noop"), "true");
        assert_eq!(super::value(&again, "effects"), "0");
    } else {
        assert_ne!(super::value(&again, "noop"), "true");
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_backup_repair_publishes_the_missing_marker() {
    if child_handled() {
        return;
    }
    let name = test_name("a_backup_repair_publishes_the_missing_marker");
    let dir = super::scratch("missing-marker");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    copy_backup(&dir);
    spoil_head(&dir);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let cold = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&cold, "noop"), "true");
    let retried = super::fact(&super::spawn(&dir, "native", &name));
    let succeeded = super::value(&retried, "tag") == "world/deliver-v1"
        && super::value(&retried, "reason") == "-";
    if succeeded {
        assert!(
            dir.join("deliver-native").is_file(),
            "success left the marker missing: {retried}"
        );
    }
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    if succeeded {
        assert_eq!(super::value(&again, "noop"), "true");
        assert_eq!(super::value(&again, "effects"), "0");
    } else {
        assert_ne!(super::value(&again, "noop"), "true");
        assert!(
            dir.join("deliver-native").is_file() || super::value(&again, "noop") != "true",
            "marker stayed missing after {retried}"
        );
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_head_sync_does_not_seal_without_a_backup_ledger() {
    if child_handled() {
        return;
    }
    let name = test_name("a_failed_head_sync_does_not_seal_without_a_backup_ledger");
    let dir = super::scratch("unsealed-backup");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1", "{native}");
    assert_eq!(super::value(&native, "noop"), "false", "{native}");
    copy_backup(&dir);
    fs::remove_file(dir.join("seal")).expect("seal");
    fs::remove_file(dir.join("ledger.bak")).expect("ledger.bak");
    let cold = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1")],
    ));
    assert_eq!(
        super::value(&failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::value(&again, "reason"),
        "native-uncommitted",
        "{again}"
    );
    assert_ne!(super::value(&again, "noop"), "true", "{again}");
    let _ = fs::remove_dir_all(dir);
}

fn child_handled() -> bool {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            true
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            true
        }
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            true
        }
        Some("pair") => {
            run_pair();
            true
        }
        Some("current") => {
            let root =
                std::path::PathBuf::from(std::env::var("SIM_WORLD_RESOLVED_ROOT").expect("root"));
            let current = super::super::verified_generation(&root, "deliver", "native").is_some();
            println!("GENERATION_CURRENT {current}");
            true
        }
        Some("admit") => {
            super::print_record(&crate::recover::run("admit").expect("admit"));
            true
        }
        Some("named-seed") => {
            super::print_record(
                &crate::deliver::command(&["native".into(), "a".repeat(64)])
                    .expect("named delivery"),
            );
            true
        }
        Some("overlap") => {
            overlap::run_overlap();
            true
        }
        Some("backup-swap") => {
            overlap::run_backup_swap();
            true
        }
        Some("budget") => {
            overlap::run_budget();
            true
        }
        Some("supersede") => {
            overlap::run_supersede();
            true
        }
        Some("switch-retry") => {
            overlap::run_switch_retry(false);
            true
        }
        Some("note-gap") => {
            overlap::run_switch_retry(true);
            true
        }
        Some("absent-lock") => {
            overlap::run_absent_lock();
            true
        }
        Some("held-order") => {
            held::run_held_order();
            true
        }
        Some("malformed-record") => {
            held::run_malformed_record();
            true
        }
        Some("failed-finish") => {
            held::run_failed_finish();
            true
        }
        Some(other) => panic!("unexpected child {other}"),
        None => false,
    }
}

fn run_pair() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let base = staged_names(&dir);
    let first = thread::spawn(|| crate::deliver::catalog("native").expect("first"));
    wait_file(&dir.join("cooperate-arrived-0"));
    let after_first = staged_names(&dir);
    let first_name = added(&after_first, &base);
    let second = thread::spawn(|| crate::deliver::catalog("native").expect("second"));
    wait_file(&dir.join("cooperate-arrived-1"));
    let after_second = staged_names(&dir);
    let second_name = added(&after_second, &after_first);
    fs::write(dir.join("cooperate-release"), b"1\n").expect("release");
    let first_record = first.join().expect("first join");
    fs::write(dir.join("cooperate-release"), b"2\n").expect("release");
    let second_record = second.join().expect("second join");
    super::print_record(&first_record);
    super::print_record(&second_record);
    println!("COOPERATE_FIRST {first_name}");
    println!("COOPERATE_SECOND {second_name}");
}

fn added(after: &[String], before: &[String]) -> String {
    let mut names = after
        .iter()
        .filter(|name| !before.contains(*name))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 1, "before {before:?} after {after:?}");
    names.pop().expect("name")
}

fn wait_file(path: &Path) {
    let started = Instant::now();
    while !path.exists() {
        if started.elapsed() > Duration::from_secs(20) {
            panic!("timed out waiting for {}", path.display());
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn test_name(name: &str) -> String {
    format!("converge::native_store::tests::generation_tests::{name}")
}

fn copy_backup(dir: &Path) {
    for part in ["ledger", "head", "seal"] {
        let backup = dir.join(format!("{part}.bak"));
        fs::copy(dir.join(part), &backup).expect(part);
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).expect("mode");
    }
}

fn spoil_head(dir: &Path) {
    let text = fs::read_to_string(dir.join("head")).expect("head");
    let rest = text.strip_prefix("sha256 ").expect("receipt");
    let (first, tail) = rest.split_at(1);
    let flipped = if first == "0" { "1" } else { "0" };
    let path = dir.join("head");
    fs::write(&path, format!("sha256 {flipped}{tail}")).expect("head");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("mode");
}

fn staged_names(dir: &Path) -> Vec<String> {
    let mut names = fs::read_dir(dir)
        .expect("store")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".n."))
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn native_lines(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| {
            line.split_once("NATIVE_RESULT ")
                .map(|(_, result)| result.to_owned())
        })
        .collect()
}

fn label(stdout: &str, prefix: &str) -> String {
    stdout
        .lines()
        .find_map(|line| line.split_once(prefix).map(|(_, value)| value))
        .unwrap_or_else(|| panic!("missing {prefix} in {stdout}"))
        .to_owned()
}

fn journal_bytes(dir: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    collect(&dir.join("caller"), &mut out);
    out
}

fn collect(dir: &Path, out: &mut Vec<u8>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if let Ok(bytes) = fs::read(&path) {
            out.extend(bytes);
        }
    }
}

#[path = "native_store_overlap_tests.rs"]
mod overlap;

#[path = "native_store_held_tests.rs"]
mod held;

#[path = "native_store_succession_tests.rs"]
mod succession;

fn clear_cooperate(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let text = name.to_string_lossy();
        if text.starts_with("cooperate-") {
            let _ = fs::remove_file(entry.path());
        }
    }
}
