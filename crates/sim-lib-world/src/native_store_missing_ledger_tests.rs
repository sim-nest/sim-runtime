// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[path = "native_store_first_writer_tests.rs"]
mod first_writer;
#[test]
fn seal_observed_on_the_missing_ledger_path() {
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
    let name = "converge::native_store::tests::decision::missing_ledger::seal_observed_on_the_missing_ledger_path";
    // Present: the ledger is missing but the primary and
    // backup seals are present. The attempt refuses, yet
    // cleanup still observes the seal through the backup
    // and removes the open.
    let dir = super::super::scratch("decision-missing-ledger-present");
    super::deliver(&dir, name);
    for part in ["ledger", "head", "seal"] {
        fs::copy(dir.join(part), dir.join(format!("{part}.bak"))).expect(part);
    }
    fs::remove_file(dir.join("ledger")).expect("ledger");
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let head_before = fs::read(dir.join("head")).expect("head");
    let seal_before = fs::read(dir.join("seal")).expect("seal");
    let attempt = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&attempt, "reason"),
        "native-unretained",
        "{attempt}"
    );
    assert!(
        !super::read_repair(&dir).starts_with(b"open "),
        "cleanup skipped the seal read on the missing-ledger path"
    );
    assert_eq!(fs::read(dir.join("head")).expect("head"), head_before);
    assert_eq!(fs::read(dir.join("seal")).expect("seal"), seal_before);
    let fresh = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&fresh, "reason"),
        "native-uncommitted",
        "{fresh}"
    );
    let _ = fs::remove_dir_all(&dir);
    // Denied: the ledger is missing and the primary seal
    // cannot be read (head replaced by a directory). The
    // attempt refuses and the open is kept.
    let dir = super::super::scratch("decision-missing-ledger-denied");
    super::deliver(&dir, name);
    fs::remove_file(dir.join("ledger")).expect("ledger");
    fs::remove_file(dir.join("head")).expect("head");
    fs::create_dir(dir.join("head")).expect("head as directory");
    let attempt = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&attempt, "reason"),
        "native-unretained",
        "{attempt}"
    );
    assert!(
        super::read_repair(&dir).starts_with(b"open "),
        "cleanup removed open while the primary seal was denied"
    );
    let fresh = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&fresh, "reason"),
        "native-uncommitted",
        "{fresh}"
    );
    assert_ne!(super::super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(&dir);
    // Clean: every receipt and the marker are gone, so the
    // missing ledger is a first install, not a gap.
    let dir = super::super::scratch("decision-missing-ledger-clean");
    super::deliver(&dir, name);
    for part in ["ledger", "head", "seal", "deliver-native"] {
        let _ = fs::remove_file(dir.join(part));
    }
    let attempt = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&attempt, "tag"),
        "world/deliver-v1",
        "{attempt}"
    );
    assert_eq!(super::super::value(&attempt, "noop"), "false", "{attempt}");
    let fresh = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&fresh, "tag"),
        "world/deliver-v1",
        "{fresh}"
    );
    assert_eq!(super::super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(&dir);
}
