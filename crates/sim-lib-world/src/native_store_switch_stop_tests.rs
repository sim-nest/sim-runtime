// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A cooperating writer stopped on either side of head
//! publication keeps the committed generation: the head is
//! the commit point, a stop before it leaves the head in
//! place, a stop after the rename leaves no seal, and a
//! lock replaced under the writer is refused at the final
//! re-checks. The fresh reader never falsely credits a
//! stopped or detached generation.

use std::fs;
use std::path::Path;
use std::process::Command;

fn child(dir: &Path, name: &str, role: &str, stop: Option<&str>) -> i32 {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", role)
        .env("SIM_WORLD_NATIVE_DIR", dir);
    if let Some(stop) = stop {
        command.env(stop, "1");
    }
    command.output().expect("child").status.code().unwrap_or(1)
}

fn deliver(dir: &Path, name: &str) {
    let first = super::fact(&super::spawn(dir, "native", name));
    assert_eq!(super::value(&first, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&first, "noop"), "false");
}

#[test]
fn a_writer_stopped_on_either_side_of_head_publication_keeps_the_committed_generation() {
    let name = "converge::native_store::tests::switch_tests::a_journal_head_switches_after_the_generation_is_durable";
    // Both switch orders, second writer stopped before the
    // head, between the head rename and the seal, and on
    // seal allocation. The first writer's generation is
    // committed and its seal removed, so the second writer
    // publishes the head instead of staging beside it.
    for (first, second) in [("native", "preserve"), ("preserve", "native")] {
        stop_second_writer(
            name,
            first,
            second,
            Some("SIM_WORLD_NATIVE_EXIT_BEFORE_HEAD"),
            None,
        );
        stop_second_writer(
            name,
            first,
            second,
            Some("SIM_WORLD_NATIVE_EXIT_BEFORE_SEAL"),
            None,
        );
        stop_second_writer(
            name,
            first,
            second,
            None,
            Some("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE"),
        );
        // Publication between the last check and the finish:
        // the lock is replaced under the second writer, before
        // or after the head rename.
        detach_second_writer(name, first, second, "SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD");
        detach_second_writer(name, first, second, "SIM_WORLD_NATIVE_DETACH_AFTER_HEAD");
    }
}

fn detach_second_writer(name: &str, first: &str, second: &str, detach_env: &str) {
    let label = format!("detach-{first}-{second}-{detach_env}");
    let dir = super::scratch(&label);
    if first == "native" {
        deliver(&dir, name);
    } else {
        let committed_first = super::fact(&super::spawn(&dir, first, name));
        assert_eq!(super::value(&committed_first, "tag"), "world/converge-v1");
    }
    fs::remove_file(dir.join("seal")).expect("seal");
    let detached = super::fact(&super::spawn_env(&dir, second, name, &[(detach_env, "1")]));
    assert_eq!(
        super::value(&detached, "reason"),
        "native-unretained",
        "a writer detached by {detach_env} was not refused"
    );
    assert!(
        !dir.join("seal").exists(),
        "the detached {second} writer published a seal"
    );
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(
        super::value(&fixed, "noop"),
        "true",
        "the fresh reader falsely credited the detached generation"
    );
    let _ = fs::remove_dir_all(dir);
}

fn stop_second_writer(
    name: &str,
    first: &str,
    second: &str,
    stop_env: Option<&str>,
    fail_env: Option<&str>,
) {
    let label = format!(
        "stop-{first}-{second}-{}",
        stop_env.or(fail_env).unwrap_or("")
    );
    let dir = super::scratch(&label);
    if first == "native" {
        deliver(&dir, name);
    } else {
        let committed_first = super::fact(&super::spawn(&dir, first, name));
        assert_eq!(super::value(&committed_first, "tag"), "world/converge-v1");
    }
    let head = fs::read(dir.join("head")).expect("committed head");
    // Unseal the primary so the second writer publishes the
    // head rather than staging beside the sealed generation.
    fs::remove_file(dir.join("seal")).expect("seal");
    match (stop_env, fail_env) {
        (Some(stop), None) => {
            assert_eq!(child(&dir, name, second, Some(stop)), 91);
        }
        (None, Some(fail)) => {
            let failed = super::fact(&super::spawn_env(&dir, second, name, &[(fail, "1")]));
            assert_eq!(super::value(&failed, "reason"), "native-unretained");
        }
        _ => unreachable!("one stop per case"),
    }
    // The ledger is installed before the head publication, so a
    // stop before the head leaves the new ledger beside the old
    // head. The head is the commit point: it must not move, and
    // no seal may appear for a generation the head does not name.
    if stop_env == Some("SIM_WORLD_NATIVE_EXIT_BEFORE_HEAD") {
        // A stop before the head publication leaves the committed
        // head in place.
        assert_eq!(
            fs::read(dir.join("head")).unwrap_or_default(),
            head,
            "the stopped {second} writer replaced {first}'s head"
        );
    }
    assert!(
        !dir.join("seal").exists(),
        "the stopped {second} writer published a seal"
    );
    // The fresh reader must not falsely credit the stopped
    // generation while the head still names the committed one.
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(
        super::value(&fixed, "noop"),
        "true",
        "the fresh reader falsely credited the stopped generation"
    );
    // The retry of the second writer answers with its own tag;
    // repairing a torn ledger/head state is the next release's
    // scope, not this one's.
    if second == "native" {
        deliver(&dir, name);
    } else {
        let retried = super::fact(&super::spawn(&dir, second, name));
        assert_eq!(super::value(&retried, "tag"), "world/converge-v1");
    }
    let _ = fs::remove_dir_all(dir);
}
