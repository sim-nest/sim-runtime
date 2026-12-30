// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

fn ledger_pub(dir: &std::path::Path) -> String {
    let ledger = fs::read_to_string(dir.join("ledger")).expect("ledger");
    ledger
        .lines()
        .next()
        .and_then(|line| line.strip_prefix("pub "))
        .expect("pub line")
        .to_owned()
}

fn repair_record(dir: &std::path::Path) -> String {
    fs::read_to_string(dir.join("repair-deliver-native")).expect("repair record")
}

#[test]
fn third_retry_answers_for_the_winning_writer() {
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
    let name = "converge::native_store::tests::generation_tests::succession::third_r37::third_retry_answers_for_the_winning_writer";
    // The first writer pauses after its switch; a
    // same-law rival finishes first and wins. The
    // resumed first writer refuses.
    let dir = super::super::super::scratch("r37-third-retry");
    let mut paused = super::PauseChild::spawn(
        &dir,
        name,
        "cooperate-finish-arrived-0",
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    );
    paused.wait_arrived();
    let winner_pub = ledger_pub(&dir);
    let rival_line = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&rival_line, "noop"),
        "false",
        "{rival_line}"
    );
    assert_eq!(repair_record(&dir), "done 1\n");
    fs::write(dir.join("cooperate-finish-release"), b"1").expect("release");
    let first_retry = super::super::super::fact(&paused.finish());
    assert_eq!(
        super::super::super::value(&first_retry, "reason"),
        "native-unretained",
        "{first_retry}"
    );
    // The second retry runs with the lock generation
    // rewritten. It refuses and leaves its own open
    // behind, not the winner's settled record.
    let issued_lock = fs::read(dir.join(".lock")).expect("issued lock bytes");
    let mut rewritten = vec![b'c'; 64];
    rewritten.push(b'\n');
    fs::write(dir.join(".lock"), &rewritten).expect("rewrite generation");
    let second_retry = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&second_retry, "reason"),
        "native-unretained",
        "{second_retry}"
    );
    assert_eq!(repair_record(&dir), "open 2\n");
    // The third retry, with the issued lock bytes
    // restored, answers for the winning writer: it
    // settles its own open, the ledger still names
    // the winner's issued publication, and the cold
    // reader does zero work.
    fs::write(dir.join(".lock"), &issued_lock).expect("restore issued lock");
    let third_retry = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&third_retry, "tag"),
        "world/deliver-v1",
        "{third_retry}"
    );
    assert_eq!(
        super::super::super::value(&third_retry, "noop"),
        "false",
        "{third_retry}"
    );
    assert_eq!(repair_record(&dir), "done 2\n");
    assert_eq!(
        ledger_pub(&dir),
        winner_pub,
        "the third retry re-issued the publication"
    );
    let cold = super::super::super::fact(&super::super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::super::value(&cold, "effects"), "0", "{cold}");
    assert_eq!(ledger_pub(&dir), winner_pub);
    fs::remove_dir_all(&dir).expect("scratch");
}
