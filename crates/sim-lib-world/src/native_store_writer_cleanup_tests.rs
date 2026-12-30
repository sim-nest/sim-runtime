// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[test]
fn seal_observed_at_writer_cleanup() {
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
    let name =
        "converge::native_store::tests::decision::writer_cleanup::seal_observed_at_writer_cleanup";
    // Sealed: the primary seal is readable, so writer
    // cleanup may drop the unsynced open.
    let dir = super::super::scratch("decision-writer-cleanup-sealed");
    super::deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let attempt = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_POST_SYNC", "1")],
    ));
    assert_eq!(
        super::super::value(&attempt, "reason"),
        "native-unretained",
        "{attempt}"
    );
    assert!(
        !super::read_repair(&dir).starts_with(b"open "),
        "cleanup dropped nothing after observing the sealed primary"
    );
    let _ = fs::remove_dir_all(&dir);
    // Denied: the primary seal cannot be read, so writer
    // cleanup keeps the open instead of deciding on the
    // failed sync alone.
    let dir = super::super::scratch("decision-writer-cleanup-denied");
    super::deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let attempt = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_POST_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_READ", "1"),
        ],
    ));
    assert_eq!(
        super::super::value(&attempt, "reason"),
        "native-unretained",
        "{attempt}"
    );
    assert!(
        super::read_repair(&dir).starts_with(b"open "),
        "cleanup dropped the open without observing the primary seal"
    );
    let _ = fs::remove_dir_all(&dir);
    // Clean: no receipts at all, so the seal is absent and
    // the unsynced open may go; the next attempt installs.
    let dir = super::super::scratch("decision-writer-cleanup-clean");
    let attempt = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_POST_SYNC", "1")],
    ));
    assert_eq!(
        super::super::value(&attempt, "reason"),
        "native-unretained",
        "{attempt}"
    );
    assert!(
        !super::read_repair(&dir).starts_with(b"open "),
        "cleanup kept the open on a clean first install"
    );
    let retry = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&retry, "tag"),
        "world/deliver-v1",
        "{retry}"
    );
    assert_eq!(super::super::value(&retry, "noop"), "false", "{retry}");
    let fresh = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(super::super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(&dir);
}
