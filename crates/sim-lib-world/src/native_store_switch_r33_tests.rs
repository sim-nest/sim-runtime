// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

fn assert_done(dir: &std::path::Path) {
    assert!(
        fs::read(dir.join("repair-deliver-native"))
            .expect("retained receipt")
            .starts_with(b"done "),
        "the rival did not finish the repair"
    );
}

fn ledger_pub(dir: &std::path::Path) -> String {
    let ledger = fs::read_to_string(dir.join("ledger")).expect("ledger");
    ledger
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("pub "))
        .expect("pub line")
        .to_owned()
}

fn assert_cold_recovers_delivery(dir: &std::path::Path, name: &str, winner_pub: &str) {
    let cold = super::super::super::fact(&super::super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::super::value(&cold, "effects"), "0", "{cold}");
    // Bind the credit to the winner's issued original:
    // the final ledger still names the publication the
    // winner issued, not a re-qualification.
    assert_eq!(
        ledger_pub(dir),
        winner_pub,
        "the final ledger does not name the winner's issued publication"
    );
}

#[test]
fn both_writers_qualify_on_each_side_of_the_switch() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("preserve") => {
            super::super::super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::generation_tests::succession::switch_r33::both_writers_qualify_on_each_side_of_the_switch";
    // Switch before the final check: the native writer
    // pauses before its switch. A same-law rival that
    // finishes first makes the resumed writer refuse;
    // a different-law rival leaves both qualified, and
    // the cold reader recovers the issued original.
    for rival in ["native", "preserve"] {
        let dir = super::super::super::scratch(&format!("r33-before-{rival}"));
        let mut paused = super::PauseChild::spawn(
            &dir,
            name,
            "cooperate-arrived-0",
            &[("SIM_WORLD_NATIVE_COOPERATE", "1")],
        );
        paused.wait_arrived();
        let rival_line = super::super::super::fact(&super::super::super::spawn(&dir, rival, name));
        if rival == "native" {
            assert_eq!(
                super::super::super::value(&rival_line, "noop"),
                "false",
                "{rival_line}"
            );
            assert_done(&dir);
        } else {
            // The different-law rival qualifies on its
            // own law: it completes its drive.
            assert_eq!(
                super::super::super::value(&rival_line, "tag"),
                "world/converge-v1",
                "{rival_line}"
            );
            assert_ne!(
                super::super::super::value(&rival_line, "invokes"),
                "0",
                "{rival_line}"
            );
        }
        // The paused writer installed its ledger
        // before pausing, so the ledger already
        // names its issued publication.
        let issued_pub = ledger_pub(&dir);
        fs::write(dir.join("cooperate-release"), b"1").expect("release");
        let reply = super::super::super::fact(&paused.finish());
        if rival == "native" {
            assert_eq!(
                super::super::super::value(&reply, "reason"),
                "native-unretained",
                "{reply}"
            );
            assert_cold_recovers_delivery(&dir, name, &issued_pub);
        } else {
            assert_eq!(
                super::super::super::value(&reply, "tag"),
                "world/deliver-v1",
                "{reply}"
            );
            assert_eq!(super::super::super::value(&reply, "noop"), "false", "{reply}");
            assert_cold_recovers_delivery(&dir, name, &issued_pub);
        }
        fs::remove_dir_all(&dir).expect("scratch");
    }
    // Switch after the final check: the native writer
    // pauses after its switch, finish pending. A
    // same-law rival that finishes first makes the
    // resumed writer refuse; a different-law rival
    // leaves both qualified, and the cold reader
    // recovers the issued original.
    for rival in ["native", "preserve"] {
        let dir = super::super::super::scratch(&format!("r33-after-{rival}"));
        let mut paused = super::PauseChild::spawn(
            &dir,
            name,
            "cooperate-finish-arrived-0",
            &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
        );
        paused.wait_arrived();
        // The paused writer has already switched, so
        // the ledger names its issued publication.
        let issued_pub = ledger_pub(&dir);
        let rival_line = super::super::super::fact(&super::super::super::spawn(&dir, rival, name));
        if rival == "native" {
            assert_eq!(
                super::super::super::value(&rival_line, "noop"),
                "false",
                "{rival_line}"
            );
            assert_done(&dir);
        } else {
            // The different-law rival qualifies on its
            // own law: it completes its drive.
            assert_eq!(
                super::super::super::value(&rival_line, "tag"),
                "world/converge-v1",
                "{rival_line}"
            );
            assert_ne!(
                super::super::super::value(&rival_line, "invokes"),
                "0",
                "{rival_line}"
            );
        }
        fs::write(dir.join("cooperate-finish-release"), b"1").expect("release");
        let reply = super::super::super::fact(&paused.finish());
        if rival == "native" {
            assert_eq!(
                super::super::super::value(&reply, "reason"),
                "native-unretained",
                "{reply}"
            );
            assert_cold_recovers_delivery(&dir, name, &issued_pub);
        } else {
            assert_eq!(
                super::super::super::value(&reply, "tag"),
                "world/deliver-v1",
                "{reply}"
            );
            assert_eq!(super::super::super::value(&reply, "noop"), "false", "{reply}");
            assert_cold_recovers_delivery(&dir, name, &issued_pub);
        }
        fs::remove_dir_all(&dir).expect("scratch");
    }
}
