// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::process::Command;

#[test]
fn prior_publication_stays_reachable_until_one_durable_switch() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("preserve") => {
            super::super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("admit") => {
            super::super::print_record(&crate::recover::run("admit").expect("admit"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::decision::switch::prior_publication_stays_reachable_until_one_durable_switch";
    let dir = super::super::scratch("decision-switch-reachable");
    super::deliver(&dir, name);
    let before = super::snapshot(&dir);
    // B stages beside while A is committed, then the
    // process stops before the one durable switch.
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
        super::snapshot(&dir),
        before,
        "the staged B rewrote the prior publication before the switch"
    );
    assert!(
        fs::read_dir(&dir)
            .expect("scratch")
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy().starts_with(".n.")),
        "B was not staged beside the prior publication"
    );
    let fresh = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&fresh, "tag"),
        "world/deliver-v1",
        "{fresh}"
    );
    assert_eq!(super::super::value(&fresh, "noop"), "true", "{fresh}");
    // The retry completes the single durable switch and
    // commits B; A stays credited by the cold reader.
    let retry = super::super::fact(&super::super::spawn(&dir, "preserve", name));
    assert_eq!(
        super::super::value(&retry, "tag"),
        "world/converge-v1",
        "{retry}"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    fs::remove_dir_all(&dir).expect("scratch");
}
