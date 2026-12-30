// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;
use std::process::{Command, Stdio};

fn spawn_change(dir: &Path, role: &str, change: &str, name: &str) -> String {
    super::super::super::spawn_env(dir, role, name, &[("SIM_WORLD_NATIVE_CHANGE", change)])
}

fn spawn_exit_after_switch(dir: &Path, role: &str, change: &str, name: &str) -> i32 {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", role)
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .env("SIM_WORLD_NATIVE_CHANGE", change)
        .env("SIM_WORLD_NATIVE_EXIT_AFTER_SWITCH", "1")
        .stdin(Stdio::null());
    let output = command.output().expect("later process");
    assert_eq!(
        output.status.code(),
        Some(91),
        "reply-lost child did not stop after the switch\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.status.code().expect("exit code")
}

fn entries(dir: &Path, kind: &str, case: &str, change: &str) -> usize {
    super::open_journal(&dir.join("caller").join(kind).join(case).join(change))
        .verified_snapshot()
        .map(|snapshot| snapshot.entries().len())
        .unwrap_or(0)
}

#[test]
fn recovery_survives_a_later_append() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some(role @ ("preserve" | "honest")) => {
            let mut args = vec![role.to_owned()];
            args.extend(std::env::var("SIM_WORLD_NATIVE_CHANGE").ok());
            super::super::super::print_record(&crate::converge::command(&args).expect("converge"));
            return;
        }
        Some(role @ ("native" | "fixed")) => {
            let law = if role == "fixed" { "native-fixed" } else { "native" };
            let mut args = vec![law.to_owned()];
            args.extend(std::env::var("SIM_WORLD_NATIVE_CHANGE").ok());
            super::super::super::print_record(&crate::deliver::command(&args).expect("delivery"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::generation_tests::succession::later_append::recovery_survives_a_later_append";
    let dir = super::super::super::scratch("decision-later-append");
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let c = "c".repeat(64);
    // A commits with its reply delivered.
    let first = super::super::super::fact(&spawn_change(&dir, "preserve", &a, name));
    assert_eq!(super::super::super::value(&first, "tag"), "world/converge-v1", "{first}");
    assert_eq!(entries(&dir, "converge", "preserve", &a), 1);
    // B commits, but the reply is lost: the child stops
    // after the head switches and prints nothing.
    spawn_exit_after_switch(&dir, "preserve", &b, name);
    assert_eq!(
        entries(&dir, "converge", "preserve", &b),
        1,
        "B did not commit before its reply was lost"
    );
    // C appends under a new head while B is unresolved.
    let third = super::super::super::fact(&spawn_change(&dir, "honest", &c, name));
    assert_eq!(super::super::super::value(&third, "tag"), "world/converge-v1", "{third}");
    assert_eq!(entries(&dir, "converge", "honest", &c), 1);
    // A reopens from verified history with no repeated
    // effects: same invokes as the first attempt, no
    // new journal entry.
    let reopen_a = super::super::super::fact(&spawn_change(&dir, "preserve", &a, name));
    assert_eq!(
        super::super::super::value(&reopen_a, "invokes"),
        super::super::super::value(&first, "invokes"),
        "{reopen_a}"
    );
    assert_eq!(super::super::super::value(&reopen_a, "effects"), "0", "{reopen_a}");
    assert_eq!(entries(&dir, "converge", "preserve", &a), 1);
    // B resolves once from verified history: its entry
    // stays single and no effect repeats.
    let reopen_b = super::super::super::fact(&spawn_change(&dir, "preserve", &b, name));
    assert_eq!(
        super::super::super::value(&reopen_b, "tag"),
        "world/converge-v1",
        "{reopen_b}"
    );
    assert_eq!(
        super::super::super::value(&reopen_b, "invokes"),
        super::super::super::value(&first, "invokes"),
        "{reopen_b}"
    );
    assert_eq!(super::super::super::value(&reopen_b, "effects"), "0", "{reopen_b}");
    assert_eq!(
        entries(&dir, "converge", "preserve", &b),
        1,
        "B was re-published instead of resolving from verified history"
    );
    std::fs::remove_dir_all(&dir).expect("scratch");
}

