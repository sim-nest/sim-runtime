// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn journal_bytes(dir: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    collect(&dir.join("caller"), &mut out);
    out
}

fn collect(dir: &Path, out: &mut Vec<u8>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if let Ok(bytes) = fs::read(&path) {
            out.extend(bytes);
        }
    }
}

#[test]
fn eligible_delivery_and_cold_replay_are_proved_separately() {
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
    let name = "converge::native_store::tests::reject_tests::separate_r40::eligible_delivery_and_cold_replay_are_proved_separately";
    let dir = super::super::scratch("separate-delivery-replay");
    // The delivery proof: its own writer delivers
    // and the journal records the publication.
    let writer = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&writer, "tag"),
        "world/deliver-v1",
        "{writer}"
    );
    assert_eq!(super::super::value(&writer, "noop"), "false", "{writer}");
    let journal = journal_bytes(&dir);
    assert!(!journal.is_empty(), "the delivery wrote no journal");
    // The replay proof, separately: a cold reader
    // does zero work and leaves the journal alone.
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    assert_eq!(journal_bytes(&dir), journal, "the cold replay appended");
    // The replay verifies the sealed original, not
    // the journal entry: with the seal gone the
    // cold reader refuses even though the journal
    // still records the delivery.
    let seal = fs::read(dir.join("seal")).expect("seal");
    fs::remove_file(dir.join("seal")).expect("unseal");
    let unsealed = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&unsealed, "reason"),
        "native-uncommitted",
        "{unsealed}"
    );
    assert_eq!(journal_bytes(&dir), journal, "the refusal appended");
    // Restoring the sealed original restores the
    // cold proof; the delivery proof is not reused.
    fs::write(dir.join("seal"), &seal).expect("reseal");
    fs::set_permissions(dir.join("seal"), fs::Permissions::from_mode(0o600)).expect("seal mode");
    let restored = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(super::super::value(&restored, "noop"), "true", "{restored}");
    assert_eq!(super::super::value(&restored, "effects"), "0", "{restored}");
    assert_eq!(journal_bytes(&dir), journal);
    fs::remove_dir_all(&dir).expect("scratch");
}
