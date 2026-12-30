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

fn assert_cold_zero_work(dir: &std::path::Path, name: &str, winner_pub: &str) {
    let cold = super::super::super::fact(&super::super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::super::value(&cold, "effects"), "0", "{cold}");
    assert_eq!(
        ledger_pub(dir),
        winner_pub,
        "the final ledger does not name the winner's issued publication"
    );
}

#[test]
fn finish_carries_the_generation_the_retry_verified() {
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
    let name = "converge::native_store::tests::generation_tests::succession::verified_r36::finish_carries_the_generation_the_retry_verified";
    // Control: the verified pair survives the pause
    // after the switch; the resumed writer finishes
    // and the cold reader does zero work.
    let dir = super::super::super::scratch("r36-control");
    let mut paused = super::PauseChild::spawn(
        &dir,
        name,
        "cooperate-finish-arrived-0",
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    );
    paused.wait_arrived();
    let issued_pub = ledger_pub(&dir);
    fs::write(dir.join("cooperate-finish-release"), b"1").expect("release");
    let reply = super::super::super::fact(&paused.finish());
    assert_eq!(
        super::super::super::value(&reply, "tag"),
        "world/deliver-v1",
        "{reply}"
    );
    assert_eq!(super::super::super::value(&reply, "noop"), "false", "{reply}");
    assert_cold_zero_work(&dir, name, &issued_pub);
    fs::remove_dir_all(&dir).expect("scratch");
    // Generation intervention: the lock generation is
    // rewritten while the writer is paused after its
    // switch. The finish must refuse, because it must
    // carry the generation verified at preparation;
    // restoring the issued lock bytes lets a clean
    // retry finish and the cold reader do zero work.
    let dir = super::super::super::scratch("r36-generation");
    let mut paused = super::PauseChild::spawn(
        &dir,
        name,
        "cooperate-finish-arrived-0",
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    );
    paused.wait_arrived();
    let issued_pub = ledger_pub(&dir);
    let issued_lock = fs::read(dir.join(".lock")).expect("issued lock bytes");
    let mut rewritten = vec![b'c'; 64];
    rewritten.push(b'\n');
    fs::write(dir.join(".lock"), &rewritten).expect("rewrite generation");
    fs::write(dir.join("cooperate-finish-release"), b"1").expect("release");
    let reply = super::super::super::fact(&paused.finish());
    assert_eq!(
        super::super::super::value(&reply, "reason"),
        "native-unretained",
        "{reply}"
    );
    fs::write(dir.join(".lock"), &issued_lock).expect("restore issued lock");
    let retry = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&retry, "tag"),
        "world/deliver-v1",
        "{retry}"
    );
    assert_eq!(super::super::super::value(&retry, "noop"), "false", "{retry}");
    assert_cold_zero_work(&dir, name, &issued_pub);
    fs::remove_dir_all(&dir).expect("scratch");
    // B intervenes: a same-law rival finishes while
    // the writer is paused after its switch. The
    // resumed writer refuses, and the cold reader
    // recovers the winner's issued original with
    // zero work.
    let dir = super::super::super::scratch("r36-rival");
    let mut paused = super::PauseChild::spawn(
        &dir,
        name,
        "cooperate-finish-arrived-0",
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    );
    paused.wait_arrived();
    let issued_pub = ledger_pub(&dir);
    let rival_line = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&rival_line, "noop"),
        "false",
        "{rival_line}"
    );
    assert_done(&dir);
    fs::write(dir.join("cooperate-finish-release"), b"1").expect("release");
    let reply = super::super::super::fact(&paused.finish());
    assert_eq!(
        super::super::super::value(&reply, "reason"),
        "native-unretained",
        "{reply}"
    );
    assert_cold_zero_work(&dir, name, &issued_pub);
    fs::remove_dir_all(&dir).expect("scratch");
}
