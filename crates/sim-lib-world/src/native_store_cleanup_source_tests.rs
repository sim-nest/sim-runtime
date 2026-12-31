// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[test]
fn prior_delivery_source_preserved_when_cleanup_read_faults() {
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
    let name = "converge::native_store::tests::decision::cleanup_source::prior_delivery_source_preserved_when_cleanup_read_faults";
    let dir = super::super::scratch("decision-cleanup-source");
    super::deliver(&dir, name);
    super::interrupt(&dir, name);
    let readable = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(super::super::value(&readable, "noop"), "true", "{readable}");
    let before = super::snapshot(&dir);
    let _faulted = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_CLEANUP_LEDGER", "1")],
    ));
    assert!(
        !super::read_repair(&dir).starts_with(b"open "),
        "a cleanup ledger miss left open over the committed delivery"
    );
    assert_eq!(
        super::snapshot(&dir),
        before,
        "the cleanup read fault rewrote the prior delivery source"
    );
    let fresh = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&fresh, "tag"),
        "world/deliver-v1",
        "{fresh}"
    );
    assert_eq!(super::super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}
