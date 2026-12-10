// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Caller observations for a vanished journal and a stale open id.
//!
//! Each test uses the real writer and a separate cold reader. A failed
//! attempt must leave an open repair that the cold reader refuses.

use std::fs;
use std::path::Path;

#[test]
fn first_finish_settles_its_own_pinned_open_record() {
    if child_delivery() {
        return;
    }
    use std::os::unix::fs::MetadataExt;
    let test = test_name("first_finish_settles_its_own_pinned_open_record");
    let dir = super::super::scratch("first-held");
    let mut first = PauseChild::spawn(
        &dir,
        &test,
        "cooperate-finish-arrived-0",
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    );
    first.wait_arrived();
    let head = plain_head(&dir);
    let mut rival = PauseChild::spawn(
        &dir,
        &test,
        "pinned-open-arrived",
        &[("SIM_WORLD_NATIVE_PAUSE_PINNED_OPEN", "1")],
    );
    rival.wait_arrived();
    let record = dir.join("repair-deliver-native");
    let hold = dir.join("repair-deliver-native.hold");
    let open = fs::read(&record).expect("open record");
    assert!(open.starts_with(b"open "));
    assert_eq!(
        fs::metadata(&record).unwrap().ino(),
        fs::metadata(&hold).unwrap().ino()
    );
    drop(rival); // The process stops after linking the hold and before installing done.
    fs::write(dir.join("cooperate-finish-release"), b"1").expect("release first writer");
    let first = super::super::fact(&first.finish());
    assert_eq!(super::super::value(&first, "noop"), "false", "{first}");
    assert!(!record.exists() && !hold.exists());
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    assert_eq!(plain_head(&dir), head);
    println!("pending hold first={first} cold={cold}");
    fs::remove_dir_all(dir).expect("scratch");
}

#[test]
fn an_unconfirmed_first_done_keeps_the_reader_uncommitted() {
    if child_delivery() {
        return;
    }
    let test = test_name("an_unconfirmed_first_done_keeps_the_reader_uncommitted");
    let dir = super::super::scratch("first-unconfirmed");
    let reply = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REWRITE", "1"),
        ],
    ));
    assert_unretained(&reply, "unconfirmed first done");
    let head = plain_head(&dir);
    let open = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    assert!(open.starts_with(b"open ") || dir.join("repair-deliver-native.hold").exists());
    assert_cold_uncommitted(&dir, &test, "unconfirmed first done");
    assert_eq!(plain_head(&dir), head);
    println!("unconfirmed first done writer={reply}");
    fs::remove_dir_all(dir).expect("scratch");
}

#[test]
fn first_finish_settles_before_cleaning_the_repair_record() {
    if child_delivery() {
        return;
    }
    use std::os::unix::fs::{PermissionsExt, symlink};
    let test = test_name("first_finish_settles_before_cleaning_the_repair_record");
    for retain_done in [false, true] {
        let dir = super::super::scratch("first-done");
        let mut writer = PauseChild::spawn(
            &dir,
            &test,
            "first-done-arrived",
            &[("SIM_WORLD_NATIVE_PAUSE_FIRST_DONE", "1")],
        );
        writer.wait_arrived();
        let head = plain_head(&dir);
        let name = dir.join("repair-deliver-native");
        let done = fs::read(&name).expect("settled first publication");
        assert!(done.starts_with(b"done "));
        assert!(!dir.join("repair-deliver-native.hold").exists());
        let release = dir.with_extension("release");
        symlink(&release, dir.join("first-done-release")).expect("release outside state");
        if retain_done {
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o500)).expect("prevent cleanup");
        }
        fs::write(&release, b"1").expect("release writer");
        let reply = super::super::fact(&writer.finish());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("restore access");
        fs::remove_file(release).expect("release");
        assert_eq!(super::super::value(&reply, "noop"), "false", "{reply}");
        if retain_done {
            assert_eq!(fs::read(name).expect("retained done"), done);
        } else {
            assert!(!name.exists());
        }
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
        assert_eq!(plain_head(&dir), head);
        println!("retained done={retain_done} writer={reply} cold={cold}");
        fs::remove_dir_all(dir).expect("scratch");
    }
}

#[test]
fn a_failed_first_finish_never_credits_a_cold_reader() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_failed_first_finish_never_credits_a_cold_reader");
    let dir = super::super::scratch("first-finish");
    let failed = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_open_retry(&dir, &failed);
    assert_cold_refuses(&dir, &name);
    let repaired = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert_eq!(
        super::super::value(&repaired, "tag"),
        "world/deliver-v1",
        "{repaired}"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    fs::remove_dir_all(dir).expect("scratch");
}

#[test]
fn a_vanished_second_journal_is_not_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_vanished_second_journal_is_not_zero_work");
    let dir = super::super::scratch("vanished-second");
    assert_plain_delivery(&dir, &name);
    let failed = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &name,
        &[
            ("SIM_WORLD_NATIVE_DROP_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
        ],
    ));
    assert_open_retry(&dir, &failed);
    assert_cold_refuses(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lost_verified_journal_is_not_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_lost_verified_journal_is_not_zero_work");
    let dir = super::super::scratch("lost-verified");
    assert_plain_delivery(&dir, &name);
    let failed = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &name,
        &[
            ("SIM_WORLD_NATIVE_DROP_VERIFIED_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
        ],
    ));
    assert_open_retry(&dir, &failed);
    assert_cold_refuses(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lost_plain_head_is_recovered_under_the_lock() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_lost_plain_head_is_recovered_under_the_lock");
    let dir = super::super::scratch("lost-plain-head");
    assert_plain_delivery(&dir, &name);
    let wrote = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_LOSE_PLAIN_HEAD", "1")],
    ));
    assert_eq!(
        super::super::value(&wrote, "tag"),
        "world/deliver-v1",
        "{wrote}"
    );
    let repair = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    assert!(
        repair.starts_with(b"done "),
        "the recovery did not close open: {repair:?}"
    );
    match crate::converge::caller_journal::bound_in(&dir, "deliver", "native") {
        crate::converge::caller_journal::Bound::Plain => {}
        crate::converge::caller_journal::Bound::Generation(found, _) => {
            panic!("generation {found} is not the recovered plain head");
        }
        crate::converge::caller_journal::Bound::Unreadable => {
            panic!("the recovered directory is not the plain head");
        }
        crate::converge::caller_journal::Bound::Mismatch => {
            panic!("the recovered directory is not the plain head");
        }
    }
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lost_ack_on_the_recovered_head_keeps_that_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_lost_ack_on_the_recovered_head_keeps_that_head");
    let dir = super::super::scratch("lost-plain-ack");
    assert_plain_delivery(&dir, &name);
    let wrote = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &name,
        &[
            ("SIM_WORLD_NATIVE_LOSE_PLAIN_HEAD", "1"),
            ("SIM_WORLD_NATIVE_LOSE_JOURNAL_ACK", "1"),
        ],
    ));
    assert_eq!(
        super::super::value(&wrote, "tag"),
        "world/deliver-v1",
        "{wrote}"
    );
    let repair = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    assert!(
        repair.starts_with(b"done "),
        "the lost acknowledgement left the repair open: {repair:?}"
    );
    match crate::converge::caller_journal::bound_in(&dir, "deliver", "native") {
        crate::converge::caller_journal::Bound::Plain => {}
        crate::converge::caller_journal::Bound::Generation(found, _) => {
            panic!("generation {found} replaced the recovered plain head");
        }
        crate::converge::caller_journal::Bound::Unreadable => {
            panic!("the recovered directory is not the plain head");
        }
        crate::converge::caller_journal::Bound::Mismatch => {
            panic!("the recovered directory is not the plain head");
        }
    }
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_fresh_change_does_not_inherit_an_open_repair() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("inherit") => {
            run_inherit();
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_fresh_change_does_not_inherit_an_open_repair");
    let dir = super::super::scratch("inherit-open");
    assert_plain_delivery(&dir, &name);
    let out = super::super::spawn_env(
        &dir,
        "inherit",
        &name,
        &[
            ("SIM_WORLD_NATIVE_DROP_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
        ],
    );
    let lines: Vec<_> = out
        .lines()
        .filter(|line| line.contains("NATIVE_RESULT"))
        .map(str::to_owned)
        .collect();
    assert_eq!(lines.len(), 2, "{out}");
    assert_eq!(
        super::super::value(&lines[0], "reason"),
        "native-unretained",
        "{out}"
    );
    assert_eq!(
        super::super::value(&lines[1], "tag"),
        "world/deliver-gap-v1",
        "{out}"
    );
    assert_eq!(
        super::super::value(&lines[1], "reason"),
        "native-unretained",
        "{out}"
    );
    let before = labeled(&out, "INHERIT_BEFORE ");
    let repair = labeled(&out, "INHERIT_REPAIR ");
    assert!(before.starts_with("open "), "{out}");
    assert_eq!(before, repair, "{out}");
    assert_eq!(labeled(&out, "INHERIT_SAME "), "true", "{out}");
    assert_eq!(labeled(&out, "INHERIT_LOCK "), "true", "{out}");
    assert_eq!(labeled(&out, "INHERIT_GREW "), "false", "{out}");
    let _ = fs::remove_dir_all(dir);
}

fn run_inherit() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let failed = crate::deliver::catalog("native").expect("retry");
    super::super::print_record(&failed);
    println!("INHERIT_LOCK {}", dir.join(".lock").is_file());
    let before = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    println!(
        "INHERIT_BEFORE {}",
        String::from_utf8_lossy(&before).trim_end()
    );
    let change = "b".repeat(64);
    let record = crate::deliver::command(&["native".to_owned(), change.clone()]).expect("change");
    super::super::print_record(&record);
    let after = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    println!(
        "INHERIT_REPAIR {}",
        String::from_utf8_lossy(&after).trim_end()
    );
    println!("INHERIT_SAME {}", before == after);
    let state = dir
        .join("caller")
        .join("deliver")
        .join("native")
        .join(change)
        .join("state");
    println!("INHERIT_GREW {}", state.is_file());
}

#[test]
fn a_recreated_directory_is_not_a_matching_plain_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("recreate") => {
            run_recreate();
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_recreated_directory_is_not_a_matching_plain_head");
    let dir = super::super::scratch("recreated-dir");
    assert_plain_delivery(&dir, &name);
    let out = super::super::spawn_env(
        &dir,
        "recreate",
        &name,
        &[
            ("SIM_WORLD_NATIVE_DROP_VERIFIED_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_NOTE", "1"),
        ],
    );
    assert_open_retry(&dir, &super::super::fact(&out));
    assert_eq!(labeled(&out, "RECREATED_NAMED "), "ran", "{out}");
    assert_cold_refuses(&dir, &name);
    let _ = fs::remove_dir_all(dir);
}

fn run_recreate() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let retry = std::thread::spawn(|| crate::deliver::catalog("native").expect("retry"));
    super::wait_file(&dir.join("note-arrived-0"));
    let journal = dir.join("caller").join("deliver").join("native");
    assert!(!journal.exists(), "the verified journal was not dropped");
    let change = "c".repeat(64);
    let named = crate::deliver::command(&["native".to_owned(), change]).expect("named");
    assert!(
        journal.is_dir(),
        "the named writer did not recreate the directory"
    );
    fs::write(dir.join("note-release-0"), b"1\n").expect("note release");
    let record = retry.join().expect("retry join");
    super::super::print_record(&record);
    super::super::print_record(&named);
    println!("RECREATED_NAMED ran");
}

#[test]
fn a_lookup_miss_during_the_note_keeps_the_verified_generation() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("note-rebuild") => {
            run_note_rebuild();
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_lookup_miss_during_the_note_keeps_the_verified_generation");
    let dir = super::super::scratch("note-rebuild");
    let preserved = super::super::fact(&super::super::spawn(&dir, "preserve", &name));
    assert_eq!(
        super::super::value(&preserved, "tag"),
        "world/converge-v1",
        "{preserved}"
    );
    let paired = super::super::spawn_env(
        &dir,
        "note-rebuild",
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_NOTE", "1"),
        ],
    );
    let lines: Vec<_> = paired
        .lines()
        .filter(|line| line.contains("NATIVE_RESULT"))
        .map(str::to_owned)
        .collect();
    assert_eq!(lines.len(), 3, "{paired}");
    assert_eq!(
        labeled(&paired, "SWITCH_HEAD "),
        labeled(&paired, "SWITCH_SECOND "),
        "{paired}"
    );
    assert_eq!(
        super::super::value(&lines[1], "tag"),
        "world/deliver-gap-v1",
        "{paired}"
    );
    assert_eq!(
        super::super::value(&lines[1], "reason"),
        "native-unretained",
        "{paired}"
    );
    assert_eq!(
        super::super::value(&lines[2], "tag"),
        "world/deliver-v1",
        "{paired}"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    let _ = fs::remove_dir_all(dir);
}

fn run_note_rebuild() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let base = super::staged_names(&dir);
    let first = std::thread::spawn(|| crate::deliver::catalog("native").expect("first"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    let mid = super::staged_names(&dir);
    let _first_name = one_added(&mid, &base);
    let second = std::thread::spawn(|| crate::deliver::catalog("native").expect("second"));
    super::wait_file(&dir.join("cooperate-arrived-1"));
    let staged = super::staged_names(&dir);
    let second_name = one_added(&staged, &mid);
    fs::write(dir.join("cooperate-release"), b"1\n").expect("first release");
    super::wait_file(&dir.join("cooperate-finish-arrived-0"));
    let retry = std::thread::spawn(|| crate::deliver::catalog("native").expect("retry"));
    super::wait_file(&dir.join("cooperate-arrived-2"));
    fs::write(dir.join("cooperate-release-2"), b"1\n").expect("retry release");
    super::wait_file(&dir.join("note-arrived-0"));
    let journal = dir.join("caller").join("deliver").join("native");
    fs::remove_dir_all(&journal).expect("drop verified journal");
    assert!(!journal.exists(), "the lookup directory is still present");
    fs::write(dir.join("note-release-0"), b"1\n").expect("note release");
    let retry_record = retry.join().expect("retry join");
    assert!(!journal.exists(), "a missing staged parent cannot finish");
    fs::write(dir.join("cooperate-release"), b"2\n").expect("second release");
    super::wait_file(&dir.join("cooperate-finish-arrived-1"));
    assert!(journal.is_dir(), "the second writer did not republish");
    fs::write(dir.join("cooperate-finish-release"), b"2\n").expect("rest finish");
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
        crate::converge::caller_journal::Bound::Mismatch => panic!("mismatch head"),
    }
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

fn assert_plain_delivery(dir: &Path, name: &str) {
    let wrote = super::super::fact(&super::super::spawn(dir, "native", name));
    assert_eq!(
        super::super::value(&wrote, "tag"),
        "world/deliver-v1",
        "{wrote}"
    );
    assert_eq!(super::super::value(&wrote, "noop"), "false", "{wrote}");
    assert!(!dir.join("repair-deliver-native").exists(), "{wrote}");
    assert!(!dir.join("repair-deliver-native.hold").exists(), "{wrote}");
    let replay = super::super::fact(&super::super::spawn(dir, "fixed", name));
    assert_eq!(super::super::value(&replay, "noop"), "true", "{replay}");
    assert_eq!(super::super::value(&replay, "reason"), "-", "{replay}");
}

fn assert_open_retry(dir: &Path, failed: &str) {
    assert_eq!(
        super::super::value(failed, "tag"),
        "world/deliver-gap-v1",
        "{failed}"
    );
    assert_eq!(
        super::super::value(failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    let repair = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    assert!(repair.starts_with(b"open "), "missing open: {repair:?}");
    let journal = dir.join("caller").join("deliver").join("native");
    assert!(journal.is_dir(), "the retry did not publish the journal");
    match crate::converge::caller_journal::bound_in(dir, "deliver", "native") {
        crate::converge::caller_journal::Bound::Plain => {}
        crate::converge::caller_journal::Bound::Generation(name, _) => {
            panic!("generation {name} is not the unscoped plain payload");
        }
        crate::converge::caller_journal::Bound::Unreadable => {
            panic!("the directory is not the unscoped plain payload");
        }
        crate::converge::caller_journal::Bound::Mismatch => {
            panic!("the directory is not the unscoped plain payload");
        }
    }
}

fn assert_cold_refuses(dir: &Path, name: &str) {
    let cold = super::super::fact(&super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-gap-v1",
        "{cold}"
    );
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "-", "{cold}");
}

fn labeled<'a>(text: &'a str, prefix: &str) -> &'a str {
    text.lines()
        .find_map(|line| line.strip_prefix(prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"))
}

fn test_name(name: &str) -> String {
    format!("converge::native_store::tests::generation_tests::succession::{name}")
}

include!("native_store_recovery_tests.rs");
