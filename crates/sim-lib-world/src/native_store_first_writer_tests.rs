// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

fn corrupt_seal(dir: &std::path::Path, name: &str) {
    let good = fs::read(dir.join("seal")).expect("seal");
    fs::write(dir.join("seal"), format!("sha256 {}\n", "0".repeat(64))).expect("foreign seal");
    let corrupted = super::super::super::fact(&super::super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&corrupted, "reason"),
        "native-uncommitted",
        "{corrupted}"
    );
    assert_ne!(
        super::super::super::value(&corrupted, "noop"),
        "true",
        "{corrupted}"
    );
    fs::write(dir.join("seal"), &good).expect("restore seal");
    let restored = super::super::super::fact(&super::super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&restored, "tag"),
        "world/deliver-v1",
        "{restored}"
    );
    assert_eq!(
        super::super::super::value(&restored, "noop"),
        "true",
        "{restored}"
    );
}

#[test]
fn delivery_reopens_with_its_own_bytes_under_either_first_writer() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::super::print_record(
                &crate::deliver::catalog("native").expect("delivery"),
            );
            return;
        }
        Some("fixed") => {
            super::super::super::print_record(
                &crate::deliver::catalog("native-fixed").expect("fixed"),
            );
            return;
        }
        Some("preserve") => {
            super::super::super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("admit") => {
            super::super::super::print_record(&crate::recover::run("admit").expect("admit"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::decision::missing_ledger::first_writer::delivery_reopens_with_its_own_bytes_under_either_first_writer";
    // Preserve first: delivery reopens with its own bytes.
    let dir = super::super::super::scratch("decision-first-writer-preserve");
    let first = super::super::super::fact(&super::super::super::spawn(&dir, "preserve", name));
    assert_eq!(
        super::super::super::value(&first, "tag"),
        "world/converge-v1",
        "{first}"
    );
    let second = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&second, "tag"),
        "world/deliver-v1",
        "{second}"
    );
    assert_eq!(
        super::super::super::value(&second, "noop"),
        "false",
        "{second}"
    );
    assert_eq!(
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("seal")).expect("seal"),
        "delivery did not settle its own head and seal"
    );
    let cold = super::super::super::fact(&super::super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::super::value(&cold, "noop"), "true", "{cold}");
    corrupt_seal(&dir, name);
    fs::remove_dir_all(&dir).expect("scratch");
    // Delivery first, then preserve, then delivery reopens
    // with its own bytes.
    let dir = super::super::super::scratch("decision-first-writer-delivery");
    let first = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&first, "tag"),
        "world/deliver-v1",
        "{first}"
    );
    assert_eq!(
        super::super::super::value(&first, "noop"),
        "false",
        "{first}"
    );
    let second = super::super::super::fact(&super::super::super::spawn(&dir, "preserve", name));
    assert_eq!(
        super::super::super::value(&second, "tag"),
        "world/converge-v1",
        "{second}"
    );
    let reopen = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&reopen, "tag"),
        "world/deliver-v1",
        "{reopen}"
    );
    assert_eq!(
        super::super::super::value(&reopen, "noop"),
        "false",
        "{reopen}"
    );
    assert_eq!(
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("seal")).expect("seal"),
        "reopened delivery did not settle its own head and seal"
    );
    let cold = super::super::super::fact(&super::super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::super::value(&cold, "noop"), "true", "{cold}");
    corrupt_seal(&dir, name);
    fs::remove_dir_all(&dir).expect("scratch");
}
