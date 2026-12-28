// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::path::Path;
use std::process::Command;

fn snapshot(dir: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (
        fs::read(dir.join("ledger")).unwrap_or_default(),
        fs::read(dir.join("head")).unwrap_or_default(),
        fs::read(dir.join("seal")).unwrap_or_default(),
    )
}

fn staged_count(dir: &Path) -> usize {
    fs::read_dir(dir)
        .expect("scratch")
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".n."))
        .count()
}

#[test]
fn retry_runs_on_the_state_the_interruption_left() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("preserve") => {
            super::super::super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::generation_tests::succession::left_r42::retry_runs_on_the_state_the_interruption_left";
    let dir = super::super::super::scratch("retry-left-state");
    // A commits. B then stages beside while A is
    // committed, and the process stops before the
    // one durable switch: the left state is A's
    // publication, a settled `done 1` record, and
    // one staged beside file.
    let first = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(super::super::super::value(&first, "tag"), "world/deliver-v1", "{first}");
    assert_eq!(super::super::super::value(&first, "noop"), "false", "{first}");
    let before = snapshot(&dir);
    let stopped = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "preserve")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH", "1")
        .output()
        .expect("interrupted preserve");
    assert_eq!(
        stopped.status.code(),
        Some(91),
        "preserve did not stop before the switch"
    );
    assert_eq!(
        snapshot(&dir),
        before,
        "the interrupted attempt rewrote the left state"
    );
    assert_eq!(staged_count(&dir), 1, "B was not staged beside");
    assert_eq!(
        fs::read_to_string(dir.join("repair-deliver-native")).expect("record"),
        "done 1\n"
    );
    // The retry proceeds from the left state: it
    // completes B's switch without resetting the
    // record or rewriting A's publication, and the
    // cold reader still credits A at zero work.
    let retry = super::super::super::fact(&super::super::super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_DEBUG_BEGIN", "1")],
    ));
    eprintln!(
        "DEBUG retry begin={:?} finish={:?}",
        fs::read_to_string(dir.join("debug-begin")).ok(),
        fs::read_to_string(dir.join("debug-finish")).ok()
    );
    assert_eq!(
        super::super::super::value(&retry, "tag"),
        "world/converge-v1",
        "{retry}"
    );
    assert_ne!(
        super::super::super::value(&retry, "invokes"),
        "0",
        "{retry}"
    );
    assert_eq!(
        fs::read_to_string(dir.join("repair-deliver-native")).expect("record"),
        "done 1\n",
        "the retry reset the left record"
    );
    assert_eq!(
        snapshot(&dir),
        before,
        "the retry rewrote the left publication"
    );
    let cold = super::super::super::fact(&super::super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::super::value(&cold, "effects"), "0", "{cold}");
    fs::remove_dir_all(&dir).expect("scratch");
}
