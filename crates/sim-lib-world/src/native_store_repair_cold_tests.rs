// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cold caller disproves a repair before freeze: at an
//! injected fsync failure the writer refuses with zero
//! effects and the cold reader reports the delivery
//! uncommitted, never zero work. A fixture that never
//! reaches the fsync call proves nothing, so the healthy
//! control first commits past the same barrier.

use std::fs;

#[test]
fn a_cold_caller_disproves_a_repair_at_the_injected_fsync_failure() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::repair_cold::a_cold_caller_disproves_a_repair_at_the_injected_fsync_failure";

    // Healthy control: the same fixture commits past the
    // fsync barrier without injection.
    let control = super::scratch("repair-cold-control");
    let first = super::fact(&super::spawn(&control, "native", name));
    assert_eq!(super::value(&first, "noop"), "false");
    let fixed = super::fact(&super::spawn(&control, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(control);

    // Injected EIO at the head-publication fsync: the writer
    // refuses and performs zero effects.
    let dir = super::scratch("repair-cold-eio");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1")],
    ));
    assert_eq!(
        super::value(&failed, "reason"),
        "native-unretained",
        "the writer acknowledged past a failed barrier"
    );
    assert_eq!(
        super::value(&failed, "effects"),
        "0",
        "the failed writer performed effects"
    );

    // The cold caller disproves the repair: uncommitted,
    // never zero work.
    let cold = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::value(&cold, "reason"),
        "native-uncommitted",
        "the cold caller credited a failed repair"
    );
    assert_ne!(super::value(&cold, "noop"), "true");

    // The retry without injection commits and the cold
    // caller recovers it.
    let retried = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&retried, "noop"), "false");
    let recovered = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&recovered, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[path = "native_store_r58_tests.rs"]
mod r58;
