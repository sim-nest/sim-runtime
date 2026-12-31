// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[test]
fn injected_fault_reaches_the_deciding_read() {
    if super::child_handled() {
        return;
    }
    let name = "converge::native_store::tests::reject_tests::later_primary::injected_fault_reaches_the_deciding_read";
    // Clean arm: the preserve succeeds and the prior
    // delivery source is untouched.
    {
        let dir = super::super::scratch("deciding-read-clean");
        let _ = super::super::fact(&super::super::spawn(&dir, "native", name));
        let before = super::snapshot(&dir);
        let preserved = super::super::fact(&super::super::spawn(&dir, "preserve", name));
        assert_eq!(
            super::super::value(&preserved, "tag"),
            "world/converge-v1",
            "{preserved}"
        );
        assert_eq!(
            super::snapshot(&dir),
            before,
            "clean preserve rewrote the prior source"
        );
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        let _ = fs::remove_dir_all(dir);
    }
    // Single-hit arm: the fault armed after the first
    // primary read reaches the deciding later head sync
    // and the preserve refuses, leaving the prior source
    // untouched; the restored clean retry recovers A cold.
    {
        let dir = super::super::scratch("deciding-read-fault");
        let _ = super::super::fact(&super::super::spawn(&dir, "native", name));
        let before = super::snapshot(&dir);
        let preserved = super::super::fact(&super::super::spawn_env(
            &dir,
            "preserve",
            name,
            &[("SIM_WORLD_NATIVE_FAIL_LATER_PRIMARY", "1")],
        ));
        assert_eq!(
            super::super::value(&preserved, "reason"),
            "native-unretained",
            "{preserved}"
        );
        assert_eq!(
            super::snapshot(&dir),
            before,
            "the faulted preserve rewrote the prior source"
        );
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        let retry = super::super::fact(&super::super::spawn(&dir, "preserve", name));
        assert_eq!(
            super::super::value(&retry, "tag"),
            "world/converge-v1",
            "{retry}"
        );
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        let _ = fs::remove_dir_all(dir);
    }
}
