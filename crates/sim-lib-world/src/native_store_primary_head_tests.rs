// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn deliver(dir: &Path, name: &str) {
    let first = super::super::fact(&super::super::spawn(dir, "native", name));
    assert_eq!(super::super::value(&first, "tag"), "world/deliver-v1");
    assert_eq!(super::super::value(&first, "noop"), "false");
}

fn interrupt(dir: &Path, name: &str) {
    let stopped = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "preserve")
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH", "1")
        .output()
        .expect("interrupted preserve");
    assert_eq!(stopped.status.code(), Some(91));
}

fn backup(dir: &Path) {
    for part in ["ledger", "head", "seal"] {
        fs::copy(dir.join(part), dir.join(format!("{part}.bak"))).expect(part);
        fs::set_permissions(
            dir.join(format!("{part}.bak")),
            fs::Permissions::from_mode(0o600),
        )
        .expect("mode");
    }
}

#[test]
fn primary_head_names_the_backup() {
    if super::child_handled() {
        return;
    }
    let name = "converge::native_store::tests::generation_tests::primary_head::primary_head_names_the_backup";
    let arrange = |dir: &std::path::Path| {
        deliver(dir, name);
        backup(dir);
        interrupt(dir, name);
    };
    // Matching head: the fresh reader credits the delivery.
    {
        let dir = super::super::scratch("head-names-backup");
        arrange(&dir);
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
        assert_eq!(
            super::super::value(&cold, "tag"),
            "world/deliver-v1",
            "{cold}"
        );
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        let _ = fs::remove_dir_all(dir);
    }
    // Removing just the primary head: the fresh reader
    // refuses, the next writer refuses, and restoring the
    // head from the backup recovers both.
    {
        let dir = super::super::scratch("head-removed");
        arrange(&dir);
        fs::remove_file(dir.join("head")).expect("head");
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
        assert_eq!(
            super::super::value(&cold, "reason"),
            "native-uncommitted",
            "{cold}"
        );
        assert_eq!(super::super::value(&cold, "noop"), "-", "{cold}");
        let next = super::super::fact(&super::super::spawn(&dir, "native", name));
        assert_eq!(
            super::super::value(&next, "reason"),
            "native-unretained",
            "{next}"
        );
        fs::copy(dir.join("head.bak"), dir.join("head")).expect("restore head");
        let recovered = super::super::fact(&super::super::spawn(&dir, "native", name));
        assert_eq!(
            super::super::value(&recovered, "noop"),
            "false",
            "{recovered}"
        );
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        let _ = fs::remove_dir_all(dir);
    }
}
