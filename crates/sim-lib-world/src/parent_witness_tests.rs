// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A parent test must assert the child's result, not its exit code.
//!
//! A child that runs and prints nothing, and a child filter that
//! matches no test at all, both exit successfully. Neither carries
//! a witness. A parent that only checks the exit code passes both
//! false positives; a parent that extracts the witness fails both.

use std::process::{Command, Stdio};

const TEST: &str = "prove_union_tests::parent_witness_tests::parent_requires_the_child_witness";

/// The first line after `prefix`, or `None` when the witness is absent.
fn extract_witness(stdout: &str, prefix: &str) -> Option<String> {
    let (_, rest) = stdout.split_once(prefix)?;
    Some(rest.lines().next().unwrap_or(rest).trim().to_owned())
}

/// Spawns this test binary once, returning the exit success and stdout.
fn spawn_child(args: &[&str], role: Option<&str>) -> (bool, String) {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command.args(args).stdin(Stdio::null());
    if let Some(role) = role {
        command.env("SIM_WORLD_WITNESS_CHILD", role);
    }
    let output = command.output().expect("child process");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
    )
}

#[test]
fn parent_requires_the_child_witness() {
    if let Ok(role) = std::env::var("SIM_WORLD_WITNESS_CHILD") {
        match role.as_str() {
            "witness" => println!("WITNESS-R13 ok"),
            "silent" => {}
            other => panic!("unexpected witness child {other}"),
        }
        return;
    }

    // Healthy control: the child runs and prints its witness.
    let (success, stdout) = spawn_child(&["--exact", TEST, "--nocapture"], Some("witness"));
    assert!(success, "witness child failed\n{stdout}");
    assert_eq!(
        extract_witness(&stdout, "WITNESS-R13 ").as_deref(),
        Some("ok"),
        "the parent must recover the child's witness\n{stdout}"
    );

    // Missing-witness variant one: the child runs, exits zero,
    // and prints nothing. The exit code alone would pass it.
    let (success, stdout) = spawn_child(&["--exact", TEST, "--nocapture"], Some("silent"));
    assert!(success, "silent child failed\n{stdout}");
    assert_eq!(
        extract_witness(&stdout, "WITNESS-R13 "),
        None,
        "a silent child must fail at the parent, not pass on exit code"
    );

    // Missing-witness variant two: an empty filter matches no
    // test, so the harness exits zero with no child at all.
    let (success, stdout) = spawn_child(
        &[
            "--exact",
            "prove_union_tests::parent_witness_tests::no_such_test_xyz",
            "--nocapture",
        ],
        None,
    );
    assert!(success, "empty-filter child failed\n{stdout}");
    assert_eq!(
        extract_witness(&stdout, "WITNESS-R13 "),
        None,
        "an empty-filter pass must fail at the parent, not pass on exit code"
    );
}
