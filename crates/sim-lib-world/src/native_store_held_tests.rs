// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

#[test]
fn an_open_repair_cannot_land_inside_the_held_publish() {
    if super::child_handled() {
        return;
    }
    let name = test_name("an_open_repair_cannot_land_inside_the_held_publish");
    let dir = super::super::scratch("held-order");
    let paired = super::super::spawn_env(
        &dir,
        "held-order",
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_HELD", "1"),
        ],
    );
    assert_eq!(super::label(&paired, "HELD_WINNER "), "journal", "{paired}");
    let before: usize = super::label(&paired, "HELD_BEFORE ")
        .parse()
        .expect("before");
    let after: usize = super::label(&paired, "HELD_AFTER ").parse().expect("after");
    assert!(after > before, "{paired}");
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 1, "{paired}");
    assert_eq!(
        super::super::value(&lines[0], "reason"),
        "native-unretained",
        "{paired}"
    );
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
fn a_malformed_repair_record_does_not_unlock_the_append() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_malformed_repair_record_does_not_unlock_the_append");
    let dir = super::super::scratch("malformed-record");
    let before = super::journal_bytes(&dir);
    let paired = super::super::spawn_env(
        &dir,
        "malformed-record",
        &name,
        &[("SIM_WORLD_NATIVE_COOPERATE", "1")],
    );
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 1, "{paired}");
    assert_eq!(
        super::super::value(&lines[0], "reason"),
        "native-unretained",
        "{paired}"
    );
    assert_eq!(super::journal_bytes(&dir), before, "{paired}");
    assert_eq!(
        fs::read(dir.join("repair-deliver-native")).expect("repair"),
        b"done x\n"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let _ = fs::remove_dir_all(dir);
}

pub(super) fn run_held_order() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let before = super::journal_bytes(&dir);
    let writer = thread::spawn(|| crate::deliver::catalog("native").expect("writer"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    assert!(
        !repair_body(&dir).starts_with(b"open "),
        "repair opened before the hold"
    );
    fs::remove_file(dir.join(".lock")).expect("remove lock");
    fs::write(dir.join("cooperate-release-0"), b"1\n").expect("release prepare");
    super::wait_file(&dir.join("held-arrived-0"));
    let mut repair_writer = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", &exact_test(), "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "native")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .env("SIM_WORLD_NATIVE_MARK_ORDER", "1")
        .env_remove("SIM_WORLD_NATIVE_COOPERATE")
        .env_remove("SIM_WORLD_NATIVE_PAUSE_HELD")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("repair writer");
    super::wait_file(&dir.join("order-waiting"));
    let gap = super::journal_bytes(&dir);
    assert_eq!(gap, before, "journal changed before the publish");
    assert!(
        !repair_body(&dir).starts_with(b"open "),
        "open landed in the held interval"
    );
    assert!(repair_writer.try_wait().expect("repair poll").is_none());
    fs::write(dir.join("held-release-0"), b"1\n").expect("release publish");
    super::wait_file(&dir.join("held-arrived-1"));
    let after = super::journal_bytes(&dir);
    assert_ne!(after, before, "journal publication did not win");
    assert!(
        !repair_body(&dir).starts_with(b"open "),
        "open landed before the flock dropped"
    );
    assert!(repair_writer.try_wait().expect("repair poll").is_none());
    println!();
    println!("HELD_WINNER journal");
    println!("HELD_BEFORE {}", before.len());
    println!("HELD_AFTER {}", after.len());
    fs::write(dir.join("held-release-1"), b"1\n").expect("release flock");
    let finished = repair_writer.wait_with_output().expect("repair wait");
    assert!(
        finished.status.success(),
        "repair writer failed\n{}\n{}",
        String::from_utf8_lossy(&finished.stdout),
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(
        repair_body(&dir).starts_with(b"open "),
        "repair writer did not open after the journal won"
    );
    let record = writer.join().expect("writer join");
    super::super::print_record(&record);
}

pub(super) fn run_malformed_record() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let writer = thread::spawn(|| crate::deliver::catalog("native").expect("writer"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    assert!(
        !repair_body(&dir).starts_with(b"open "),
        "repair already open"
    );
    fs::write(dir.join("repair-deliver-native"), b"done x\n").expect("malformed");
    fs::remove_file(dir.join(".lock")).expect("remove lock");
    fs::write(dir.join("cooperate-release-0"), b"1\n").expect("release");
    let record = writer.join().expect("writer join");
    super::super::print_record(&record);
}

fn repair_body(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("repair-deliver-native")).unwrap_or_default()
}

fn exact_test() -> String {
    let mut args = std::env::args();
    while let Some(arg) = args.next() {
        if arg == "--exact" {
            return args.next().expect("exact test");
        }
    }
    panic!("missing exact test");
}

fn test_name(name: &str) -> String {
    format!("converge::native_store::tests::generation_tests::held::{name}")
}
