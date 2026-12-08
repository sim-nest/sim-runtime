// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::thread;

#[test]
fn a_recovered_staged_read_keeps_the_generation() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_recovered_staged_read_keeps_the_generation");
    let dir = super::super::scratch("recovered-read");
    prepare_staged(&dir, &name);
    let before = super::journal_bytes(&dir);
    let staged = super::staged_names(&dir);
    let retried = super::super::fact(&super::super::spawn_env(
        &dir,
        "budget",
        &name,
        &[("SIM_WORLD_NATIVE_COOPERATE", "1")],
    ));
    assert_eq!(super::super::value(&retried, "reason"), "-");
    assert_eq!(super::journal_bytes(&dir), before, "{retried}");
    assert_eq!(super::staged_names(&dir), staged, "{retried}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_staged_generation_is_not_replaced() {
    if super::child_handled() {
        return;
    }
    let name = test_name("an_unreadable_staged_generation_is_not_replaced");
    let dir = super::super::scratch("staged-open");
    prepare_staged(&dir, &name);
    let before = super::journal_bytes(&dir);
    let staged = super::staged_names(&dir);
    let path = dir.join(staged.first().expect("staged"));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).expect("mode");
    let failed = super::super::fact(&super::super::spawn(&dir, "native", &name));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("mode");
    assert_eq!(
        super::super::value(&failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    assert_eq!(super::journal_bytes(&dir), before, "{failed}");
    assert_eq!(super::staged_names(&dir), staged, "{failed}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn overlapping_writers_finish_only_the_journal_head() {
    if super::child_handled() {
        return;
    }
    let name = test_name("overlapping_writers_finish_only_the_journal_head");
    let dir = super::super::scratch("overlap");
    let preserved = super::super::fact(&super::super::spawn(&dir, "preserve", &name));
    assert_eq!(super::super::value(&preserved, "tag"), "world/converge-v1");
    let paired = super::super::spawn_env(
        &dir,
        "overlap",
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1"),
        ],
    );
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 2, "{paired}");
    let first_ok = succeeded(&lines[0]);
    let second_ok = succeeded(&lines[1]);
    assert!(first_ok != second_ok, "one writer finishes\n{paired}");
    let first = super::label(&paired, "COOPERATE_FIRST ");
    let second = super::label(&paired, "COOPERATE_SECOND ");
    let finished = if first_ok {
        first.clone()
    } else {
        second.clone()
    };
    match crate::converge::caller_journal::bound_in(&dir, "deliver", "native") {
        crate::converge::caller_journal::Bound::Generation(found, _) => {
            assert_eq!(found, second, "{paired}");
            assert_eq!(finished, second, "{paired}");
        }
        crate::converge::caller_journal::Bound::Plain => panic!("plain after {paired}"),
        crate::converge::caller_journal::Bound::Unreadable => {
            panic!("unreadable after {paired}")
        }
    }
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_backup_seal_does_not_open() {
    if super::child_handled() {
        return;
    }
    let name = test_name("an_unreadable_backup_seal_does_not_open");
    let dir = super::super::scratch("seal-bak");
    let native = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert_eq!(super::super::value(&native, "noop"), "false");
    super::copy_backup(&dir);
    super::spoil_head(&dir);
    assert_zero_work(&dir, &name);
    let before = super::journal_bytes(&dir);
    let seal = dir.join("seal.bak");
    fs::set_permissions(&seal, fs::Permissions::from_mode(0o000)).expect("mode");
    let retried = super::super::fact(&super::super::spawn(&dir, "native", &name));
    fs::set_permissions(&seal, fs::Permissions::from_mode(0o600)).expect("mode");
    let body = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    assert!(
        !body.starts_with(b"open"),
        "repair {} record {retried}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(super::journal_bytes(&dir), before, "{retried}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_stable_backup_keeps_the_absent_seal_delivery() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_stable_backup_keeps_the_absent_seal_delivery");
    let dir = super::super::scratch("stable-backup");
    prepare_staged(&dir, &name);
    super::copy_backup(&dir);
    fs::remove_file(dir.join("seal")).expect("seal");
    let staged = super::staged_names(&dir);
    let retried = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert!(succeeded(&retried), "{retried}");
    assert_eq!(super::staged_names(&dir), staged, "{retried}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_held_finish_keeps_its_journal_head() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_held_finish_keeps_its_journal_head");
    let dir = super::super::scratch("held-finish");
    let preserved = super::super::fact(&super::super::spawn(&dir, "preserve", &name));
    assert_eq!(super::super::value(&preserved, "tag"), "world/converge-v1");
    let paired = super::super::spawn_env(
        &dir,
        "supersede",
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_HOLD_FINISH", "1"),
            ("SIM_WORLD_NATIVE_MARK_PUBLISH", "1"),
        ],
    );
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 2, "{paired}");
    assert!(succeeded(&lines[0]), "{paired}");
    assert_eq!(
        super::super::value(&lines[1], "reason"),
        "native-unretained",
        "{paired}"
    );
    let head = super::label(&paired, "HOLD_HEAD ");
    match crate::converge::caller_journal::bound_in(&dir, "deliver", "native") {
        crate::converge::caller_journal::Bound::Generation(found, _) => {
            assert_eq!(found, head, "{paired}");
        }
        crate::converge::caller_journal::Bound::Plain => panic!("plain after {paired}"),
        crate::converge::caller_journal::Bound::Unreadable => panic!("unreadable after {paired}"),
    }
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_missing_primary_head_is_not_a_delivery() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_missing_primary_head_is_not_a_delivery");
    let dir = super::super::scratch("missing-head");
    prepare_staged(&dir, &name);
    super::copy_backup(&dir);
    fs::remove_file(dir.join("seal")).expect("seal");
    let retried = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_DROP_PRIMARY", "1")],
    ));
    assert_eq!(
        super::super::value(&retried, "reason"),
        "native-unretained",
        "{retried}"
    );
    assert!(!dir.join("head").exists(), "the head remained");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_backup_that_lists_the_law_finishes() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_backup_that_lists_the_law_finishes");
    let dir = super::super::scratch("listed-law");
    let native = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert_eq!(super::super::value(&native, "noop"), "false");
    super::copy_backup(&dir);
    fs::remove_file(dir.join("seal")).expect("seal");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    let staged = super::staged_names(&dir);
    let retried = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert!(succeeded(&retried), "{retried}");
    assert_eq!(super::staged_names(&dir), staged, "{retried}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_minted_backup_that_lists_the_law_finishes() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_minted_backup_that_lists_the_law_finishes");
    let dir = super::super::scratch("minted-law");
    let native = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert_eq!(super::super::value(&native, "noop"), "false");
    let lock = dir.join(".lock");
    fs::write(&lock, b"damaged\n").expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("mode");
    let minted = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert_eq!(super::super::value(&minted, "noop"), "false", "{minted}");
    super::copy_backup(&dir);
    fs::remove_file(dir.join("seal")).expect("seal");
    let staged = super::staged_names(&dir);
    let retried = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert!(succeeded(&retried), "{retried}");
    assert_eq!(super::staged_names(&dir), staged, "{retried}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_replaced_backup_seal_is_not_finished() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_replaced_backup_seal_is_not_finished");
    let dir = super::super::scratch("replaced-backup");
    prepare_staged(&dir, &name);
    super::copy_backup(&dir);
    fs::remove_file(dir.join("seal")).expect("seal");
    let before = super::journal_bytes(&dir);
    let staged = super::staged_names(&dir);
    let retried = super::super::fact(&super::super::spawn_env(
        &dir,
        "backup-swap",
        &name,
        &[("SIM_WORLD_NATIVE_COOPERATE", "1")],
    ));
    assert_eq!(
        super::super::value(&retried, "reason"),
        "native-unretained",
        "{retried}"
    );
    let reused = fs::read_to_string(dir.join("seal-reused")).unwrap_or_default();
    assert!(
        retried.contains("native-unretained"),
        "reused {reused} record {retried}"
    );
    assert_eq!(super::journal_bytes(&dir), before, "{retried}");
    assert_eq!(super::staged_names(&dir), staged, "{retried}");
    assert_zero_work(&dir, &name);
    let recovered = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert!(succeeded(&recovered), "{recovered}");
    assert_eq!(super::staged_names(&dir), staged, "{recovered}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

pub(super) fn run_overlap() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let base = super::staged_names(&dir);
    let first = thread::spawn(|| crate::deliver::catalog("native").expect("first"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    let mid = super::staged_names(&dir);
    let first_name = one_added(&mid, &base);
    let second = thread::spawn(|| crate::deliver::catalog("native").expect("second"));
    super::wait_file(&dir.join("cooperate-arrived-1"));
    let after = super::staged_names(&dir);
    let second_name = one_added(&after, &mid);
    fs::write(dir.join("cooperate-release"), b"1\n").expect("release");
    super::wait_file(&dir.join("cooperate-finish-arrived-0"));
    fs::write(dir.join("cooperate-release"), b"2\n").expect("second");
    super::wait_file(&dir.join("cooperate-finish-arrived-1"));
    fs::write(dir.join("cooperate-finish-release"), b"1\n").expect("first finish");
    let first_record = first.join().expect("first join");
    fs::write(dir.join("cooperate-finish-release"), b"2\n").expect("second finish");
    let second_record = second.join().expect("second join");
    super::super::print_record(&first_record);
    super::super::print_record(&second_record);
    println!("COOPERATE_FIRST {first_name}");
    println!("COOPERATE_SECOND {second_name}");
}

pub(super) fn run_backup_swap() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let writer = thread::spawn(|| crate::deliver::catalog("native").expect("writer"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    let seal = dir.join("seal.bak");
    let bytes = fs::read(&seal).expect("seal.bak");
    let old_ino = fs::metadata(&seal).expect("ino").ino();
    fs::remove_file(&seal).expect("remove");
    let mut reused = false;
    for _ in 0..32 {
        fs::write(&seal, &bytes).expect("rewrite");
        fs::set_permissions(&seal, fs::Permissions::from_mode(0o600)).expect("mode");
        if fs::metadata(&seal).expect("new").ino() == old_ino {
            reused = true;
            break;
        }
        fs::remove_file(&seal).expect("again");
    }
    if !seal.exists() {
        fs::write(&seal, &bytes).expect("restore");
        fs::set_permissions(&seal, fs::Permissions::from_mode(0o600)).expect("mode");
    }
    println!("SEAL_REUSED {reused}");
    fs::write(dir.join("seal-reused"), format!("{reused}\n")).expect("flag");
    fs::write(dir.join("cooperate-release"), b"1\n").expect("release");
    let record = writer.join().expect("join");
    super::super::print_record(&record);
}

pub(super) fn run_supersede() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let first = thread::spawn(|| crate::deliver::catalog("native").expect("first"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    let second = thread::spawn(|| crate::deliver::catalog("native").expect("second"));
    super::wait_file(&dir.join("cooperate-arrived-1"));
    fs::write(dir.join("cooperate-release"), b"1\n").expect("first publish");
    super::wait_file(&dir.join("hold-finish-arrived"));
    let journal = super::journal_bytes(&dir);
    let _ = fs::remove_file(dir.join("publish-entered"));
    fs::write(dir.join("cooperate-release"), b"2\n").expect("second publish");
    super::wait_file(&dir.join("publish-entered"));
    thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(
        super::journal_bytes(&dir),
        journal,
        "the later writer appended during finish"
    );
    fs::write(dir.join("hold-finish-release"), b"1\n").expect("release");
    let first_record = first.join().expect("first join");
    let second_record = second.join().expect("second join");
    super::super::print_record(&first_record);
    super::super::print_record(&second_record);
    match crate::converge::caller_journal::bound_in(&dir, "deliver", "native") {
        crate::converge::caller_journal::Bound::Generation(found, _) => {
            println!("HOLD_HEAD {found}");
        }
        crate::converge::caller_journal::Bound::Plain => panic!("plain head"),
        crate::converge::caller_journal::Bound::Unreadable => panic!("unreadable head"),
    }
}

#[test]
fn a_fast_retry_does_not_finish_another_head() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_fast_retry_does_not_finish_another_head");
    let dir = super::super::scratch("fast-retry");
    let preserved = super::super::fact(&super::super::spawn(&dir, "preserve", &name));
    assert_eq!(super::super::value(&preserved, "tag"), "world/converge-v1");
    let paired = super::super::spawn_env(
        &dir,
        "switch-retry",
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1"),
        ],
    );
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 3, "{paired}");
    let head = super::label(&paired, "SWITCH_HEAD ");
    let second = super::label(&paired, "SWITCH_SECOND ");
    assert_eq!(head, second, "{paired}");
    assert_eq!(
        super::super::value(&lines[1], "reason"),
        "native-unretained"
    );
    assert!(succeeded(&lines[2]), "{paired}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_switch_during_the_note_keeps_the_verified_generation() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_switch_during_the_note_keeps_the_verified_generation");
    let dir = super::super::scratch("note-gap");
    let preserved = super::super::fact(&super::super::spawn(&dir, "preserve", &name));
    assert_eq!(super::super::value(&preserved, "tag"), "world/converge-v1");
    let paired = super::super::spawn_env(
        &dir,
        "note-gap",
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_NOTE", "1"),
        ],
    );
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 3, "{paired}");
    let head = super::label(&paired, "SWITCH_HEAD ");
    let second = super::label(&paired, "SWITCH_SECOND ");
    assert_eq!(head, second, "{paired}");
    assert_eq!(
        super::super::value(&lines[1], "reason"),
        "native-unretained",
        "{paired}"
    );
    assert!(succeeded(&lines[2]), "{paired}");
    assert_zero_work(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_absent_lock_does_not_append_over_an_open_repair() {
    if super::child_handled() {
        return;
    }
    let name = test_name("an_absent_lock_does_not_append_over_an_open_repair");
    let dir = super::super::scratch("absent-lock");
    let before = super::journal_bytes(&dir);
    let paired = super::super::spawn_env(
        &dir,
        "absent-lock",
        &name,
        &[("SIM_WORLD_NATIVE_COOPERATE", "1")],
    );
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 2, "{paired}");
    assert_eq!(
        super::super::value(&lines[0], "reason"),
        "native-unretained",
        "{paired}"
    );
    assert_eq!(
        super::super::value(&lines[1], "reason"),
        "native-unretained",
        "{paired}"
    );
    assert_eq!(super::journal_bytes(&dir), before, "{paired}");
    let repair = fs::read(dir.join("repair-deliver-native")).expect("repair");
    assert!(repair.starts_with(b"open "), "{repair:?}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lock_lookup_error_does_not_append() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_lock_lookup_error_does_not_append");
    let dir = super::super::scratch("lock-lookup");
    let preserved = super::super::fact(&super::super::spawn(&dir, "preserve", &name));
    assert_eq!(super::super::value(&preserved, "tag"), "world/converge-v1");
    let before = super::journal_bytes(&dir);
    let failed = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_LOCK_LOOKUP", "1")],
    ));
    assert_eq!(
        super::super::value(&failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    assert_eq!(super::journal_bytes(&dir), before, "{failed}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let _ = fs::remove_dir_all(dir);
}

pub(super) fn run_absent_lock() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let first = thread::spawn(|| crate::deliver::catalog("native").expect("first"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    let repair = dir.join("repair-deliver-native");
    let early = fs::read(&repair).unwrap_or_default();
    assert!(!early.starts_with(b"open "), "first repair {early:?}");
    let second = thread::spawn(|| crate::deliver::catalog("native").expect("second"));
    super::wait_file(&dir.join("cooperate-arrived-1"));
    let open = fs::read(&repair).expect("open repair");
    assert!(open.starts_with(b"open "), "second repair {open:?}");
    assert!(dir.join(".lock").is_file(), "lock");
    fs::remove_file(dir.join(".lock")).expect("remove lock");
    fs::write(dir.join("cooperate-release-0"), b"1\n").expect("first release");
    let first_record = first.join().expect("first join");
    let still = fs::read(&repair).expect("repair remains");
    assert!(still.starts_with(b"open "), "repair after first {still:?}");
    fs::write(dir.join("cooperate-release-1"), b"1\n").expect("second release");
    let second_record = second.join().expect("second join");
    super::super::print_record(&first_record);
    super::super::print_record(&second_record);
}

pub(super) fn run_note_gap() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let base = super::staged_names(&dir);
    let first = thread::spawn(|| crate::deliver::catalog("native").expect("first"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    let mid = super::staged_names(&dir);
    let _first_name = one_added(&mid, &base);
    let second = thread::spawn(|| crate::deliver::catalog("native").expect("second"));
    super::wait_file(&dir.join("cooperate-arrived-1"));
    let staged = super::staged_names(&dir);
    let second_name = one_added(&staged, &mid);
    fs::write(dir.join("cooperate-release"), b"1\n").expect("first release");
    super::wait_file(&dir.join("cooperate-finish-arrived-0"));
    let retry = thread::spawn(|| crate::deliver::catalog("native").expect("retry"));
    super::wait_file(&dir.join("cooperate-arrived-2"));
    fs::write(dir.join("cooperate-release-2"), b"1\n").expect("retry release");
    super::wait_file(&dir.join("note-arrived-0"));
    fs::write(dir.join("cooperate-release"), b"2\n").expect("second release");
    super::wait_file(&dir.join("cooperate-finish-arrived-1"));
    fs::write(dir.join("note-release-0"), b"1\n").expect("note release");
    super::wait_file(&dir.join("cooperate-finish-arrived-2"));
    fs::write(dir.join("cooperate-finish-release-2"), b"1\n").expect("retry finish");
    let retry_record = retry.join().expect("retry join");
    fs::write(dir.join("cooperate-finish-release"), b"3\n").expect("rest finish");
    let first_record = first.join().expect("first join");
    let second_record = second.join().expect("second join");
    super::super::print_record(&first_record);
    super::super::print_record(&retry_record);
    super::super::print_record(&second_record);
    println!("SWITCH_SECOND {second_name}");
    match crate::converge::caller_journal::bound_in(&dir, "deliver", "native") {
        crate::converge::caller_journal::Bound::Generation(found, _) => {
            println!("SWITCH_HEAD {found}");
        }
        crate::converge::caller_journal::Bound::Plain => panic!("plain head"),
        crate::converge::caller_journal::Bound::Unreadable => panic!("unreadable head"),
    }
}

pub(super) fn run_switch_retry() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let base = super::staged_names(&dir);
    let first = thread::spawn(|| crate::deliver::catalog("native").expect("first"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    let mid = super::staged_names(&dir);
    let _first_name = one_added(&mid, &base);
    let second = thread::spawn(|| crate::deliver::catalog("native").expect("second"));
    super::wait_file(&dir.join("cooperate-arrived-1"));
    let staged = super::staged_names(&dir);
    let second_name = one_added(&staged, &mid);
    fs::write(dir.join("cooperate-release"), b"1\n").expect("first release");
    super::wait_file(&dir.join("cooperate-finish-arrived-0"));
    let retry = thread::spawn(|| crate::deliver::catalog("native").expect("retry"));
    super::wait_file(&dir.join("cooperate-arrived-2"));
    fs::write(dir.join("cooperate-release-2"), b"1\n").expect("retry release");
    super::wait_file(&dir.join("cooperate-finish-arrived-1"));
    fs::write(dir.join("cooperate-release"), b"2\n").expect("second release");
    super::wait_file(&dir.join("cooperate-finish-arrived-2"));
    fs::write(dir.join("cooperate-finish-release-1"), b"1\n").expect("retry finish");
    let retry_record = retry.join().expect("retry join");
    fs::write(dir.join("cooperate-finish-release"), b"3\n").expect("rest finish");
    let first_record = first.join().expect("first join");
    let second_record = second.join().expect("second join");
    super::super::print_record(&first_record);
    super::super::print_record(&retry_record);
    super::super::print_record(&second_record);
    println!("SWITCH_SECOND {second_name}");
    match crate::converge::caller_journal::bound_in(&dir, "deliver", "native") {
        crate::converge::caller_journal::Bound::Generation(found, _) => {
            println!("SWITCH_HEAD {found}");
        }
        crate::converge::caller_journal::Bound::Plain => panic!("plain head"),
        crate::converge::caller_journal::Bound::Unreadable => panic!("unreadable head"),
    }
}

pub(super) fn run_budget() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let writer = thread::spawn(|| crate::deliver::catalog("native").expect("writer"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    fs::write(dir.join("fail-staged-budget"), b"2\n").expect("budget");
    fs::write(dir.join("cooperate-release"), b"1\n").expect("release");
    let record = writer.join().expect("join");
    super::super::print_record(&record);
}

fn prepare_staged(dir: &Path, name: &str) {
    let preserved = super::super::fact(&super::super::spawn(dir, "preserve", name));
    assert_eq!(super::super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::super::fact(&super::super::spawn(dir, "native", name));
    assert_eq!(super::super::value(&native, "noop"), "false");
}

fn assert_zero_work(dir: &Path, name: &str) {
    let cold = super::super::fact(&super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
}

fn succeeded(line: &str) -> bool {
    super::super::value(line, "tag") == "world/deliver-v1"
        && super::super::value(line, "reason") == "-"
}

fn one_added(after: &[String], before: &[String]) -> String {
    let mut names = after
        .iter()
        .filter(|name| !before.contains(name))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(names.len(), 1, "before {before:?} after {after:?}");
    names.pop().expect("name")
}

fn test_name(name: &str) -> String {
    format!("converge::native_store::tests::generation_tests::overlap::{name}")
}
