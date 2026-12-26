// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Retry recovers the failed writer's own committed work
//! while a foreign marker is preserved and refused. The
//! residue is created by a real failed writer after the
//! saved bytes are taken; restoring the saved bytes in
//! the arrange phase would hide the residue and prove
//! nothing.

use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn retry_recovers_own_work_with_a_foreign_marker_present() {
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
    let name = "converge::native_store::tests::repair_residue::retry_recovers_own_work_with_a_foreign_marker_present";
    let dir = super::scratch("repair-residue-foreign");
    let first = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&first, "noop"), "false");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let head = fs::read(dir.join("head")).expect("head");
    let seal = fs::read(dir.join("seal")).expect("seal");
    let marker = fs::read(dir.join("deliver-native")).expect("marker");

    // Failed writer: the marker is missing and the repair
    // fails at its barrier, leaving open residue.
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SECOND_VIEW_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        fs::read(dir.join("repair-deliver-native"))
            .expect("open residue")
            .starts_with(b"open "),
        "the failed writer left no residue"
    );
    assert_eq!(
        fs::read(dir.join("deliver-native")).expect("empty marker"),
        b"",
        "the failed writer did not leave an empty marker"
    );

    // A foreign marker takes the empty marker's place.
    let foreign = b"foreign!!\n";
    fs::write(dir.join("deliver-native"), foreign).expect("foreign");
    fs::set_permissions(dir.join("deliver-native"), PermissionsExt::from_mode(0o600))
        .expect("mode");

    // Retry: own committed work is recovered, the foreign
    // marker is preserved and refused.
    let retried = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(
        super::value(&retried, "reason"),
        "native-unretained",
        "the foreign marker was credited"
    );
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    assert_eq!(fs::read(dir.join("head")).expect("head"), head);
    assert_eq!(fs::read(dir.join("seal")).expect("seal"), seal);
    assert_eq!(
        fs::read(dir.join("deliver-native")).expect("marker"),
        foreign,
        "the foreign marker was replaced"
    );
    assert!(
        fs::read(dir.join("repair-deliver-native"))
            .expect("open")
            .starts_with(b"open "),
        "the repair closed over a foreign marker"
    );
    let again = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&again, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("deliver-native")).expect("kept"), foreign);
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    let _ = marker;
    let _ = fs::remove_dir_all(dir);
}
