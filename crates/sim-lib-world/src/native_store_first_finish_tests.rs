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
            env.push(("SIM_WORLD_NATIVE_FIRST_HOLD_PATH_FD", "1"));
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
fn first_settlement_refuses_an_unsynced_receipt_switch() {
    if child_delivery() {
        return;
    }
    let test = test_name("first_settlement_refuses_an_unsynced_receipt_switch");
    for failed in [false, true] {
        for rollback_refused in [false, true] {
            let dir = super::super::scratch("first-switch");
            let mut env = vec![("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")];
            env.push(("SIM_WORLD_NATIVE_LOSE_FIRST_EXCHANGE_ACK", "1"));
            if failed {
                env.push(("SIM_WORLD_NATIVE_FIRST_SWITCH_PATH_FD", "1"));
            }
            if rollback_refused {
                env.push(("SIM_WORLD_NATIVE_FAIL_REPAIR_REWRITE", "1"));
            }
            let mut writer = PauseChild::spawn(&dir, &test, "cooperate-finish-arrived-0", &env);
            writer.wait_arrived();
            let head = plain_head(&dir);
            let record = dir.join("repair-deliver-native");
            let original = fs::read(&record).expect("prepared open record");
            assert!(original.starts_with(b"open "));
            fs::write(dir.join("cooperate-finish-release"), b"1").expect("release writer");
            let reply = super::super::fact(&writer.finish());
            let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
            if failed {
                assert_unretained(&reply, "receipt switch sync");
                assert_eq!(
                    fs::read(&record).expect("unsettled first publication"),
                    original
                );
                assert_eq!(super::super::value(&cold, "tag"), "world/deliver-gap-v1");
                assert_eq!(super::super::value(&cold, "reason"), "native-uncommitted");
            } else {
                assert_eq!(super::super::value(&reply, "tag"), "world/deliver-v1");
                assert_eq!(super::super::value(&reply, "noop"), "false");
                assert_eq!(super::super::value(&cold, "tag"), "world/deliver-v1");
                assert_eq!(super::super::value(&cold, "noop"), "true");
            }
            assert_eq!(super::super::value(&cold, "effects"), "0");
            assert_eq!(plain_head(&dir), head);
            println!(
                "first exchange failed_sync={failed} rewrite_refused={rollback_refused} writer={reply} cold={cold} head={head:?}"
            );
            fs::remove_dir_all(dir).expect("scratch");
        }
    }
}
