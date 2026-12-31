// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

fn rewrite_generation(dir: &Path) -> Vec<u8> {
    let path = dir.join(".lock");
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .expect("open");
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).expect("read");
    let mut next = vec![b'a'; 64];
    next.push(b'\n');
    if bytes == next {
        next = vec![b'b'; 64];
        next.push(b'\n');
    }
    file.seek(SeekFrom::Start(0)).expect("seek");
    file.write_all(&next).expect("write");
    file.set_len(next.len() as u64).expect("truncate");
    bytes
}

fn restore_generation(dir: &Path, original: &[u8]) {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(".lock"))
        .expect("reopen");
    file.seek(SeekFrom::Start(0)).expect("seek");
    file.write_all(original).expect("restore");
    file.set_len(original.len() as u64).expect("truncate");
}

fn assert_generation_gap(dir: &Path, name: &str) {
    let refused = super::super::fact(&super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::value(&refused, "tag"),
        "world/deliver-gap-v1",
        "{refused}"
    );
    assert_eq!(
        super::super::value(&refused, "reason"),
        "native-uncommitted",
        "{refused}"
    );
}

#[test]
fn opened_generation_must_match_issued_and_selected() {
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
    let name = "converge::native_store::tests::reject_tests::generation_r32::opened_generation_must_match_issued_and_selected";
    let dir = super::super::scratch("generation-r32");
    let first = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&first, "tag"),
        "world/deliver-v1",
        "{first}"
    );
    assert_eq!(super::super::value(&first, "noop"), "false", "{first}");
    // Issued, selected and opened generations agree:
    // the cold reader credits.
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    let ledger = std::fs::read(dir.join("ledger")).expect("ledger");
    // The opened generation differs from the issued
    // one (same lock file, rewritten id): the cold
    // reader refuses with the specific gap, and the
    // ledger is untouched.
    let original = rewrite_generation(&dir);
    assert_generation_gap(&dir, name);
    assert_eq!(std::fs::read(dir.join("ledger")).expect("ledger"), ledger);
    // Restoring the opened generation credits again.
    restore_generation(&dir, &original);
    let restored = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(super::super::value(&restored, "noop"), "true", "{restored}");
    // A fresh lock file (new inode, same generation
    // bytes) is not the lock the ledger selected.
    let ino_before = std::fs::metadata(dir.join(".lock")).expect("meta").ino();
    std::fs::remove_file(dir.join(".lock")).expect("remove lock");
    // Occupy the freed inode so the replacement lock
    // cannot reuse it.
    std::fs::write(dir.join(".lock-dummy"), b"").expect("dummy");
    let mut fresh = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dir.join(".lock"))
        .expect("create lock");
    fresh.write_all(&original).expect("write");
    std::fs::remove_file(dir.join(".lock-dummy")).expect("dummy removed");
    assert_ne!(
        std::fs::metadata(dir.join(".lock")).expect("meta").ino(),
        ino_before,
        "the replacement lock kept the old inode"
    );
    assert_generation_gap(&dir, name);
    assert_eq!(std::fs::read(dir.join("ledger")).expect("ledger"), ledger);
    std::fs::remove_dir_all(&dir).expect("scratch");
}
