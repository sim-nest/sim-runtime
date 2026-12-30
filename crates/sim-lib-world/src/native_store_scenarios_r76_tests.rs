// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Each recovery scenario reports on its own. The
//! parent runs eight decision scenarios as child
//! processes, collects every child's exit and
//! executed-test count, and only then reports red.
//! One early failure does not suppress the
//! remaining reports, and a child that ran no test
//! is not a pass.

const PREFIX: &str = "converge::native_store::tests::";

const SCENARIOS: [&str; 8] = [
    "reject_tests::later_primary::injected_fault_reaches_the_deciding_read",
    "decision::cleanup_read::cleanup_classified_from_the_first_read",
    "decision::deciding_io::fault_moves_to_the_io_that_decides_publication",
    "decision::missing_ledger::seal_observed_on_the_missing_ledger_path",
    "reject_tests::generation_r32::opened_generation_must_match_issued_and_selected",
    "generation_tests::succession::later_append::recovery_survives_a_later_append",
    "generation_tests::primary_head::primary_head_names_the_backup",
    "generation_tests::succession::crash_r62::crash_after_switch_with_primary_lost_preserves_the_finding",
];

#[derive(Debug)]
struct ScenarioReport {
    name: &'static str,
    exit: Option<i32>,
    tests_run: Option<usize>,
}

fn tests_run(stdout: &str) -> Option<usize> {
    // The `test result:` line reports passed and
    // failed counts on both the ok and FAILED forms;
    // their sum is how many tests actually ran.
    stdout.lines().find_map(|line| {
        let rest = line.strip_prefix("test result: ")?;
        let rest = rest.strip_prefix("ok. ").or_else(|| rest.strip_prefix("FAILED. "))?;
        let mut parts = rest.split(';');
        let passed: usize = parts.next()?.split_whitespace().next()?.parse().ok()?;
        let failed: usize = parts
            .next()?
            .split_whitespace()
            .next()?
            .parse()
            .ok()?;
        Some(passed + failed)
    })
}

fn run_scenario(scenario: &'static str, inject_failure: bool) -> ScenarioReport {
    let mut command = std::process::Command::new(std::env::current_exe().expect("test executable"));
    command.args([
        "--exact",
        &format!("{PREFIX}{scenario}"),
        "--nocapture",
        "--test-threads=1",
    ]);
    if inject_failure {
        // The injected early failure: the deciding
        // read faults on the clean arm too, so this
        // scenario fails while the rest proceed.
        command.env("SIM_WORLD_NATIVE_FAIL_LATER_PRIMARY", "1");
    }
    let Ok(output) = command.output() else {
        return ScenarioReport {
            name: scenario,
            exit: None,
            tests_run: None,
        };
    };
    ScenarioReport {
        name: scenario,
        exit: output.status.code(),
        tests_run: tests_run(&String::from_utf8_lossy(&output.stdout)),
    }
}

#[test]
fn each_recovery_scenario_reports_on_its_own() {
    let mut reports: Vec<ScenarioReport> = Vec::new();
    for (index, scenario) in SCENARIOS.iter().enumerate() {
        // Collect every scenario's result before
        // judging any of them: one early failure
        // must not suppress the later reports, and
        // a spawn failure is a report, not a panic.
        reports.push(run_scenario(scenario, index == 0));
    }
    assert_eq!(reports.len(), SCENARIOS.len());
    for (index, report) in reports.iter().enumerate() {
        assert_eq!(
            report.tests_run,
            Some(1),
            "scenario {} did not run exactly one test: {report:?}",
            report.name
        );
        if index == 0 {
            assert_ne!(
                report.exit,
                Some(0),
                "the injected scenario must be red: {report:?}"
            );
        } else {
            assert_eq!(
                report.exit,
                Some(0),
                "scenario {} is red: {report:?}",
                report.name
            );
        }
    }
}
