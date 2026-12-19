// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A second shipped hold must not replace the first trace, and a padded
//! count line must not clear support 9.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::process::Command;
use std::time::Duration;

#[test]
fn a_second_hold_keeps_the_original_trace() {
    let stage = crate::converge::native_store::private_hold_dir();
    let _clear = ClearRoot;
    crate::stage_one::set_stage_observation_root(Some(stage.clone()));
    let log = super::tests::open_log("retain-original");
    let occurrence = crate::succeed::occurrence_of(&log);
    crate::stage_one::execute_for(&occurrence).expect("stage owner");
    let document = super::tests::document(&log);
    super::super::with_native_dir(|| {
        let root = super::super::native_root().expect("native dir");
        let first = spawn_hold(&root, &occurrence);
        assert!(
            first.status.success(),
            "first hold failed: {} {}",
            String::from_utf8_lossy(&first.stdout),
            String::from_utf8_lossy(&first.stderr)
        );
        let trace_path = root.join(super::DIR_NAME).join(&occurrence);
        let commitment_path = root
            .join("stage-observations")
            .join(format!("cleanup-{occurrence}"));
        let trace = std::fs::read(&trace_path).expect("first trace");
        let commitment = std::fs::read(&commitment_path).expect("first commitment");
        assert_eq!(commitment.len(), 32);
        let second = spawn_hold(&root, &occurrence);
        assert!(
            !second.status.success(),
            "second hold replaced the original measurement"
        );
        assert_eq!(
            std::fs::read(&trace_path).expect("trace after second"),
            trace
        );
        assert_eq!(
            std::fs::read(&commitment_path).expect("commitment after second"),
            commitment
        );
        let credited = super::tests::run(&document);
        assert!(
            !super::tests::support_9(&credited),
            "original hold left support 9 open: {}",
            super::tests::field(&credited, "missing")
        );
        pad_count(&trace_path);
        assert_ne!(std::fs::read(&trace_path).expect("padded trace"), trace);
        assert_eq!(
            std::fs::read(&commitment_path).expect("commitment after pad"),
            commitment
        );
        let padded = super::tests::run(&document);
        assert!(
            super::tests::support_9(&padded),
            "padded count cleared support 9: {}",
            super::tests::field(&padded, "missing")
        );
    });
    let _ = std::fs::remove_dir_all(stage);
}

struct ClearRoot;

impl Drop for ClearRoot {
    fn drop(&mut self) {
        crate::stage_one::set_stage_observation_root(None);
    }
}

fn spawn_hold(root: &std::path::Path, occurrence: &str) -> std::process::Output {
    let mut child = Command::new(std::env::current_exe().expect("test exe"));
    child.env("SIM_WORLD_HOLD_CHILD", "1");
    child.env("SIM_WORLD_NATIVE_DIR", root);
    child.env("SIM_WORLD_HOLD_OCCURRENCE", occurrence);
    child.arg(concat!(
        "completion::native_cleanup::cleanup_retain::tests::",
        "prove_complete_reopens_the_retained_flock_by_occurrence"
    ));
    child.arg("--exact");
    child.arg("--quiet");
    child.output().expect("spawn hold")
}

#[test]
fn a_second_completion_credits_the_retained_hold() {
    let occurrence = format!("credit-kept-{}", std::process::id());
    super::super::with_native_dir(|| {
        let root = super::super::native_root().expect("native dir");
        let first = crate::completion::native_join::attached_cleanup(&occurrence, Duration::ZERO)
            .expect("first hold");
        assert!(first.holds(), "first hold did not credit");
        let trace_path = root.join(super::DIR_NAME).join(&occurrence);
        let commitment_path = root
            .join("stage-observations")
            .join(format!("cleanup-{occurrence}"));
        let trace = std::fs::read(&trace_path).expect("first trace");
        let commitment = std::fs::read(&commitment_path).expect("first commitment");
        let second_measure = super::super::observe_for(&occurrence);
        let error = second_measure.expect_err("second measure replaced the hold");
        assert!(
            error.to_string().contains("cleanup-kept"),
            "second measure was not the kept hold: {error}"
        );
        assert_eq!(
            std::fs::read(&trace_path).expect("trace after measure"),
            trace
        );
        assert_eq!(
            std::fs::read(&commitment_path).expect("commitment after measure"),
            commitment
        );
        let credited =
            crate::completion::native_join::attached_cleanup(&occurrence, Duration::ZERO)
                .expect("retained credit");
        assert!(credited.holds(), "retained hold was not credited");
        assert_eq!(credited.intervals_ns(), first.intervals_ns());
        assert_eq!(credited.occurrence(), first.occurrence());
        assert_eq!(
            std::fs::read(&trace_path).expect("trace after credit"),
            trace
        );
        assert_eq!(
            std::fs::read(&commitment_path).expect("commitment after credit"),
            commitment
        );
    });
}

fn pad_count(path: &std::path::Path) {
    let text = std::fs::read_to_string(path).expect("trace text");
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    assert!(lines.len() > 2, "trace is short");
    assert!(
        lines[2].bytes().all(|byte| byte.is_ascii_digit()) && !lines[2].starts_with('0'),
        "count is not a canonical decimal: {}",
        lines[2]
    );
    lines[2] = format!("0{}", lines[2]);
    let mut body = lines.join("\n");
    body.push('\n');
    let mut file = OpenOptions::new()
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .expect("pad");
    file.write_all(body.as_bytes()).expect("write pad");
    file.sync_all().expect("sync pad");
}
