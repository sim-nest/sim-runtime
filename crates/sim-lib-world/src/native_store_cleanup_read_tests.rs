// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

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
fn cleanup_classified_from_the_first_read() {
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
    let name = "converge::native_store::tests::decision::cleanup_read::cleanup_classified_from_the_first_read";
    // Positive arm: the ledger is unreadable, so the deciding
    // read misses and the commit fails after the open is
    // created. Cleanup must fall back to the head-names-backup
    // evidence instead of re-reading the primary seal - a
    // later primary read would see the committed primary and
    // keep the open.
    let dir = super::super::scratch("decision-cleanup-first-read");
    super::deliver(&dir, name);
    backup(&dir);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    fs::remove_file(dir.join("ledger")).expect("ledger");
    fs::create_dir(dir.join("ledger")).expect("ledger as directory");
    let before = super::snapshot(&dir);
    let _faulted = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert!(
        !super::read_repair(&dir).starts_with(b"open "),
        "cleanup kept open after the first read missed and the fallback named the law"
    );
    assert_eq!(
        super::snapshot(&dir),
        before,
        "the faulted cleanup rewrote the prior delivery source"
    );
    let fresh = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&fresh, "reason"),
        "native-uncommitted",
        "{fresh}"
    );
    assert_ne!(super::super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(&dir);
    // Negative arm: with the backup head gone, the fallback
    // cannot name the law, so the open is kept even though
    // the primary seal itself still matches.
    let dir = super::super::scratch("decision-cleanup-first-read-no-backup");
    super::deliver(&dir, name);
    backup(&dir);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    fs::remove_file(dir.join("head.bak")).expect("backup head");
    fs::remove_file(dir.join("ledger")).expect("ledger");
    fs::create_dir(dir.join("ledger")).expect("ledger as directory");
    let _faulted = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert!(
        super::read_repair(&dir).starts_with(b"open "),
        "cleanup removed open without the head-names-backup evidence"
    );
    let fresh = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&fresh, "reason"),
        "native-uncommitted",
        "{fresh}"
    );
    assert_ne!(super::super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(&dir);
}
