// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stage-command lines for native qualification tests.
//!
//! The lines are the rendered output of `ProveCommandLib::run`. They are
//! not a handwritten passing record.

use std::sync::OnceLock;

use super::super::derive_completion;

pub(super) fn append_stages(log: &str) -> String {
    let (stage_one, cold_stage) = inherited_or_computed();
    format!("{log}{stage_one}\n{cold_stage}\n")
}

pub(super) fn command_pair() -> &'static (String, String) {
    command_lines()
}

fn inherited_or_computed() -> (String, String) {
    if let (Ok(stage_one), Ok(cold_stage)) = (
        std::env::var("SIM_WORLD_STAGE_ONE"),
        std::env::var("SIM_WORLD_STAGE_COLD"),
    ) && !stage_one.is_empty()
        && !cold_stage.is_empty()
    {
        return (stage_one, cold_stage);
    }
    command_lines().clone()
}

pub(super) fn qualified_succession() -> String {
    append_stages(&super::linux_native_tests::succession_log(true))
}

fn command_lines() -> &'static (String, String) {
    static LINES: OnceLock<(String, String)> = OnceLock::new();
    LINES.get_or_init(|| {
        (
            render_run(&["prove", "run", "stage-one"]),
            render_run(&["prove", "run", "cold-stage"]),
        )
    })
}

fn render_run(args: &[&str]) -> String {
    let argv = args
        .iter()
        .map(|word| (*word).to_owned())
        .collect::<Vec<_>>();
    let datum = crate::ProveCommandLib::new()
        .run(&argv)
        .unwrap_or_else(|_| panic!("stage command {}", args[2]));
    crate::command_steps::render(&datum)
}

#[test]
fn a_native_log_without_the_stage_commands_does_not_seal() {
    let inputs =
        super::linux_native_tests::native_inputs(&super::linux_native_tests::succession_log(true));
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("stage records are required");
    assert!(
        gaps.iter()
            .any(|gap| gap.claim == 6 && gap.reason == "support-6"),
        "{gaps:?}"
    );
}
