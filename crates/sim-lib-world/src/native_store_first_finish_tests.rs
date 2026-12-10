// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#[test]
fn first_finish_settles_its_own_pinned_open_record() {
    if child_delivery() {
        return;
    }
    let test = test_name("first_finish_settles_its_own_pinned_open_record");
    for deny_sync in [false, true] {
        let dir = super::super::scratch("first-held");
        let mut env = vec![("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")];
        if deny_sync {
            env.push(("SIM_WORLD_NATIVE_FAIL_FIRST_HOLD_SYNC", "1"));
        }
        let mut first = interrupted_rival(&dir, &test, &env);
        let head = plain_head(&dir);
        let record = dir.join("repair-deliver-native");
        let hold = dir.join("repair-deliver-native.hold");
        let original = fs::read(&record).expect("pinned open");
        fs::write(dir.join("cooperate-finish-release"), b"1").expect("release first writer");
        let reply = super::super::fact(&first.finish());
        assert!(!hold.exists());
        if deny_sync {
            assert_unretained(&reply, "hold removal sync refused");
            assert_eq!(fs::read(&record).expect("open without hold"), original);
            assert_cold_uncommitted(&dir, &test, "visible after failed barrier");
            // Restore the last synced link to the same open inode, as a crash may do.
            fs::hard_link(&record, &hold).expect("restore last synced hold");
            assert_cold_uncommitted(&dir, &test, "restored durable hold");
        } else {
            assert_eq!(super::super::value(&reply, "noop"), "false", "{reply}");
            assert!(!record.exists());
            let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
            assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
            assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
            println!("pinned first cold={cold}");
        }
        assert_eq!(plain_head(&dir), head);
        println!("hold release deny_sync={deny_sync} writer={reply} head={head:?}");
        fs::remove_dir_all(dir).expect("scratch");
    }
}

fn interrupted_rival(dir: &Path, test: &str, env: &[(&str, &str)]) -> PauseChild {
    use std::os::unix::fs::MetadataExt;

    let mut first = PauseChild::spawn(dir, test, "cooperate-finish-arrived-0", env);
    first.wait_arrived();

    let mut rival = PauseChild::spawn(
        dir,
        test,
        "pinned-open-arrived",
        &[("SIM_WORLD_NATIVE_PAUSE_PINNED_OPEN", "1")],
    );
    rival.wait_arrived();
    let record = dir.join("repair-deliver-native");
    let hold = dir.join("repair-deliver-native.hold");
    let open = fs::read(&record).expect("open record");
    assert!(open.starts_with(b"open "));
    assert_eq!(
        fs::metadata(&record).unwrap().ino(),
        fs::metadata(&hold).unwrap().ino()
    );
    drop(rival); // The process stops after linking the hold and before installing done.
    first
}

#[test]
fn an_unconfirmed_first_done_keeps_the_reader_uncommitted() {
    if child_delivery() {
        return;
    }
    let test = test_name("an_unconfirmed_first_done_keeps_the_reader_uncommitted");
    let dir = super::super::scratch("first-unconfirmed");
    let reply = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REWRITE", "1"),
        ],
    ));
    assert_unretained(&reply, "unconfirmed first done");
    let head = plain_head(&dir);
    let open = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    assert!(open.starts_with(b"open ") || dir.join("repair-deliver-native.hold").exists());
    assert_cold_uncommitted(&dir, &test, "unconfirmed first done");
    assert_eq!(plain_head(&dir), head);
    println!("unconfirmed first done writer={reply}");
    fs::remove_dir_all(dir).expect("scratch");
}

#[test]
fn first_settlement_resolves_only_a_confirmed_switch() {
    if std::env::var("SIM_WORLD_NATIVE_CHILD").as_deref() == Ok("settle") {
        match crate::deliver::command(&["native".to_owned()]) {
            Ok(record) => super::super::print_record(&record),
            Err(crate::WorldError::Qualification(message)) => {
                println!("SETTLEMENT_ERROR {message}")
            }
            Err(other) => panic!("unexpected error {other}"),
        }
        return;
    }
    if child_delivery() {
        return;
    }
    let test = test_name("first_settlement_resolves_only_a_confirmed_switch");
    for skip in [true, false] {
        for deny in [false, true] {
            let dir = super::super::scratch("first-switch");
            let mut env = Vec::new();
            if skip {
                env.push(("SIM_WORLD_NATIVE_SKIP_FIRST_SWITCH", "1"));
            }
            if deny {
                env.push(("SIM_WORLD_NATIVE_DENY_FIRST_SWITCH_SYNC", "1"));
            }
            let stdout = super::super::spawn_env(&dir, "settle", &test, &env);
            let head = plain_head(&dir);
            let record = fs::read_to_string(dir.join("repair-deliver-native")).ok();
            if deny && !skip {
                let unconfirmed = super::super::fact(&super::super::spawn_env(
                    &dir,
                    "fixed",
                    &test,
                    &[("SIM_WORLD_NATIVE_DENY_REPLAY_ROOT_SYNC", "1")],
                ));
                assert_eq!(
                    super::super::value(&unconfirmed, "reason"),
                    "native-uncommitted"
                );
                assert_eq!(super::super::value(&unconfirmed, "effects"), "0");
                println!("cold without root durability={unconfirmed}");
            }
            let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
            if deny {
                assert!(stdout.contains("SETTLEMENT_ERROR indeterminate first settlement of repair-deliver-native, attempt 1"), "{stdout}");
                assert!(!stdout.contains("NATIVE_RESULT"), "{stdout}");
                assert_eq!(
                    record.as_deref(),
                    Some(if skip { "open 1\n" } else { "done 1\n" })
                );
            } else {
                let writer = super::super::fact(&stdout);
                if skip {
                    assert_unretained(&writer, "withheld first switch");
                } else {
                    assert_eq!(super::super::value(&writer, "tag"), "world/deliver-v1");
                    assert_eq!(super::super::value(&writer, "noop"), "false");
                }
            }
            if skip {
                assert_eq!(super::super::value(&cold, "tag"), "world/deliver-gap-v1");
                assert_eq!(super::super::value(&cold, "reason"), "native-uncommitted");
            } else {
                assert_eq!(super::super::value(&cold, "tag"), "world/deliver-v1");
                assert_eq!(super::super::value(&cold, "noop"), "true");
            }
            assert_eq!(super::super::value(&cold, "effects"), "0");
            assert_eq!(plain_head(&dir), head);
            let observed = if deny {
                "indeterminate".to_owned()
            } else {
                super::super::fact(&stdout)
            };
            println!(
                "first switch skipped={skip} sync denied={deny} record={record:?} cold={cold} writer={observed}"
            );
            fs::remove_dir_all(dir).expect("scratch");
        }
    }
}
