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
            ("SIM_WORLD_NATIVE_DROP_SECOND_JOURNAL", "1"),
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
    let repair = labeled(&out, "INHERIT_REPAIR ");
    assert!(repair.starts_with("open "), "{out}");
    assert_eq!(labeled(&out, "INHERIT_LOCK "), "true", "{out}");
    assert_eq!(labeled(&out, "INHERIT_GREW "), "false", "{out}");
    let _ = fs::remove_dir_all(dir);
}

fn run_inherit() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let failed = crate::deliver::catalog("native").expect("retry");
    super::super::print_record(&failed);
    println!("INHERIT_LOCK {}", dir.join(".lock").is_file());
    let repair = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    println!("INHERIT_REPAIR {}", String::from_utf8_lossy(&repair).trim());
    let change = "b".repeat(64);
    let record = crate::deliver::command(&["native".to_owned(), change.clone()]).expect("change");
    super::super::print_record(&record);
    let state = dir
        .join("caller")
        .join("deliver")
        .join("native")
        .join(change)
        .join("state");
    println!("INHERIT_GREW {}", state.is_file());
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
    assert!(
        fs::read_dir(&journal).expect("journal").next().is_some(),
        "the republished journal is empty"
    );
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
