// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn assert_credits(dir: &Path, name: &str) {
    let cold = super::super::fact(&super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
}

fn assert_refuses(dir: &Path, name: &str) {
    let cold = super::super::fact(&super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
}

#[test]
fn fresh_reader_credits_only_the_issued_delivery() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::reject_tests::credit_r41::fresh_reader_credits_only_the_issued_delivery";
    let dir = super::super::scratch("fresh-reader-credits");
    let writer = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&writer, "tag"),
        "world/deliver-v1",
        "{writer}"
    );
    assert_eq!(super::super::value(&writer, "noop"), "false", "{writer}");
    // The issued delivery: the fresh reader credits
    // it, doing zero work.
    assert_credits(&dir, name);
    // An unissued seal: a foreign digest in the seal
    // is not the issued delivery, and the fresh
    // reader refuses it.
    let seal = fs::read_to_string(dir.join("seal")).expect("seal");
    fs::write(dir.join("seal"), format!("sha256 {}\n", "0".repeat(64))).expect("foreign seal");
    fs::set_permissions(dir.join("seal"), fs::Permissions::from_mode(0o600)).expect("seal mode");
    assert_refuses(&dir, name);
    fs::write(dir.join("seal"), &seal).expect("restore seal");
    fs::set_permissions(dir.join("seal"), fs::Permissions::from_mode(0o600)).expect("seal mode");
    assert_credits(&dir, name);
    // An unissued ledger: a ledger naming a different
    // publication than the sealed original does not
    // credit, even though the seal and head agree
    // with each other.
    let ledger = fs::read_to_string(dir.join("ledger")).expect("ledger");
    let mut lines: Vec<String> = ledger.lines().map(str::to_owned).collect();
    lines[0] = format!("pub {}", "1".repeat(64));
    fs::write(dir.join("ledger"), format!("{}\n", lines.join("\n"))).expect("foreign ledger");
    fs::set_permissions(dir.join("ledger"), fs::Permissions::from_mode(0o600))
        .expect("ledger mode");
    assert_refuses(&dir, name);
    fs::write(dir.join("ledger"), &ledger).expect("restore ledger");
    fs::set_permissions(dir.join("ledger"), fs::Permissions::from_mode(0o600))
        .expect("ledger mode");
    assert_credits(&dir, name);
    fs::remove_dir_all(&dir).expect("scratch");
}
