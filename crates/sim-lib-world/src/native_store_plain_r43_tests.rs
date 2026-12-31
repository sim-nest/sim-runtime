// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::path::Path;

fn snapshot(dir: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (
        fs::read(dir.join("ledger")).unwrap_or_default(),
        fs::read(dir.join("head")).unwrap_or_default(),
        fs::read(dir.join("seal")).unwrap_or_default(),
    )
}

#[test]
fn recovery_works_without_a_prior_repair_record() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("admit") => {
            super::super::print_record(&crate::recover::run("admit").expect("admit"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::reject_tests::plain_r43::recovery_works_without_a_prior_repair_record";
    let dir = super::super::scratch("plain-recovery");
    // A plain delivery: the store holds the sealed
    // original and a settled repair record, and no
    // hold.
    let writer = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&writer, "tag"),
        "world/deliver-v1",
        "{writer}"
    );
    assert_eq!(super::super::value(&writer, "noop"), "false", "{writer}");
    assert_eq!(
        fs::read_to_string(dir.join("repair-deliver-native")).expect("repair record"),
        "done 1\n"
    );
    assert!(
        !fs::read_dir(&dir)
            .expect("scratch")
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy().starts_with("hold")),
        "a plain delivery left a hold"
    );
    let before = snapshot(&dir);
    // Remove the repair record and any hold: the
    // plain delivery itself remains.
    fs::remove_file(dir.join("repair-deliver-native")).expect("remove repair record");
    // Recovery succeeds from the plain delivery
    // itself, without a prior repair record or hold,
    // and does not fabricate one.
    let admit = super::super::fact(&super::super::spawn(&dir, "admit", name));
    assert_eq!(
        super::super::value(&admit, "tag"),
        "world/recover-v1",
        "{admit}"
    );
    assert_eq!(super::super::value(&admit, "case"), "admit", "{admit}");
    assert!(
        !dir.join("repair-deliver-native").exists(),
        "recovery fabricated a deliver repair record"
    );
    assert_eq!(
        snapshot(&dir),
        before,
        "recovery rewrote the plain delivery"
    );
    fs::remove_dir_all(&dir).expect("scratch");
}
