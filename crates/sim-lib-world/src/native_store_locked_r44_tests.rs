// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn plant(dir: &Path, body: &[u8]) {
    fs::write(dir.join("repair-deliver-native"), body).expect("plant record");
    fs::set_permissions(dir.join("repair-deliver-native"), fs::Permissions::from_mode(0o600))
        .expect("record mode");
}

#[test]
fn prepared_publication_is_decided_from_the_record_under_the_lock() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::generation_tests::succession::locked_r44::prepared_publication_is_decided_from_the_record_under_the_lock";
    // The writer pauses after its switch, before the
    // finish decision. Whatever the record says when
    // the finish re-reads it under the lock decides:
    // a foreign open, an absent record, or a foreign
    // done all refuse, and the current record is left
    // exactly as found.
    for (variant, planted) in [
        ("open-9", Some(b"open 9\n".as_slice())),
        ("absent", None),
        ("done-9", Some(b"done 9\n".as_slice())),
    ] {
        let dir = super::super::super::scratch(&format!("locked-decision-{variant}"));
        let mut paused = super::PauseChild::spawn(
            &dir,
            name,
            "cooperate-finish-arrived-0",
            &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
        );
        paused.wait_arrived();
        match planted {
            Some(body) => plant(&dir, body),
            None => {
                let _ = fs::remove_file(dir.join("repair-deliver-native"));
            }
        }
        fs::write(dir.join("cooperate-finish-release"), b"1").expect("release");
        let reply = super::super::super::fact(&paused.finish());
        assert_eq!(
            super::super::super::value(&reply, "reason"),
            "native-unretained",
            "{variant}: {reply}"
        );
        match planted {
            Some(body) => assert_eq!(
                fs::read(dir.join("repair-deliver-native")).expect("record after"),
                body,
                "{variant}: the decision rewrote the current record"
            ),
            None => assert!(
                !dir.join("repair-deliver-native").exists(),
                "{variant}: the decision recreated the record"
            ),
        }
        fs::remove_dir_all(&dir).expect("scratch");
    }
}
