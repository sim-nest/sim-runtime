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
            assert!(
                fs::read(&record)
                    .expect("retained receipt")
                    .starts_with(b"done ")
            );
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

#[test]
fn a_new_writer_finishes_the_original_after_both_writers_stop() {
    if child_delivery() {
        return;
    }
    let test = test_name("a_new_writer_finishes_the_original_after_both_writers_stop");
    let dir = super::super::scratch("both-stopped");
    let first = interrupted_rival(&dir, &test, &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")]);
    let head = plain_head(&dir);
    drop(first);
    assert_cold_uncommitted(&dir, &test, "both writers stopped");
    let writer = super::super::fact(&super::super::spawn(&dir, "native", &test));
    assert_eq!(
        super::super::value(&writer, "tag"),
        "world/deliver-v1",
        "{writer}"
    );
    assert_eq!(super::super::value(&writer, "noop"), "false", "{writer}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    assert_eq!(plain_head(&dir), head);
    println!("both writers stopped: repaired={writer} cold={cold} head={head:?}");
    fs::remove_dir_all(dir).expect("scratch");
}

#[test]
fn a_pinned_open_cannot_recreate_a_withdrawn_original() {
    if child_delivery() {
        return;
    }
    let test = test_name("a_pinned_open_cannot_recreate_a_withdrawn_original");
    let dir = super::super::scratch("pinned-withdrawn");
    drop(interrupted_rival(
        &dir,
        &test,
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    ));
    let record = dir.join("repair-deliver-native");
    let hold = dir.join("repair-deliver-native.hold");
    let original = fs::read(&record).expect("pending original");
    let writer = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_DROP_VERIFIED_JOURNAL", "1")],
    ));
    assert_unretained(&writer, "pinned original withdrawn");
    assert!(!dir.join("caller/deliver/native").exists());
    assert_eq!(fs::read(record).expect("record"), original);
    assert_eq!(fs::read(hold).expect("hold"), original);
    assert_cold_uncommitted(&dir, &test, "withdrawn pinned original");
    fs::remove_dir_all(dir).expect("scratch");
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
fn open_repair_refuses_failed_post_unlink_sync() {
    if child_delivery() {
        return;
    }
    let test = test_name("open_repair_refuses_failed_post_unlink_sync");
    let dir = super::super::scratch("open-unlink-sync");
    let first = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_unretained(&first, "initial finish");
    let head = plain_head(&dir);
    let writer = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_RELEASE_PATH_FD", "1")],
    ));
    assert_unretained(&writer, "repair post-unlink fsync");
    assert!(!dir.join("repair-deliver-native.hold").exists());
    assert_cold_uncommitted(&dir, &test, "failed removal sync");
    assert_eq!(plain_head(&dir), head);
    let recovered = super::super::fact(&super::super::spawn(&dir, "native", &test));
    assert_eq!(
        super::super::value(&recovered, "noop"),
        "false",
        "{recovered}"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    assert_eq!(plain_head(&dir), head);
    println!("open repair release writer={writer} recovered={recovered} cold={cold}");
    fs::remove_dir_all(dir).expect("scratch");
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
        &[("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1")],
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
fn cold_replay_requires_its_own_sync_after_the_writer_refuses() {
    if child_delivery() {
        return;
    }
    let test = test_name("cold_replay_requires_its_own_sync_after_the_writer_refuses");
    for ordinary in [false, true] {
        let dir = super::super::scratch("unconfirmed-receipt");
        let fault = [
            ("SIM_WORLD_NATIVE_LOSE_RECEIPT_WRITE_ACK", "1"),
            ("SIM_WORLD_NATIVE_RECEIPT_RECOVERY_PATH_FD", "1"),
        ];
        let (head, output) = if ordinary {
            let original =
                interrupted_rival(&dir, &test, &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")]);
            let head = plain_head(&dir);
            drop(original);
            (head, super::super::spawn_env(&dir, "native", &test, &fault))
        } else {
            let mut writer = PauseChild::spawn(
                &dir,
                &test,
                "cooperate-finish-arrived-0",
                &[
                    ("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1"),
                    fault[0],
                    fault[1],
                ],
            );
            writer.wait_arrived();
            let head = plain_head(&dir);
            fs::write(dir.join("cooperate-finish-release"), b"1").expect("release writer");
            (head, writer.finish())
        };
        let reply = super::super::fact(&output);
        assert_unretained(&reply, "receipt write unconfirmed");
        let name = dir.join("repair-deliver-native");
        let done = fs::read(&name).expect("applied receipt");
        assert!(done.starts_with(b"done "));

        let refused = super::super::fact(&super::super::spawn_env(
            &dir,
            "fixed",
            &test,
            &[("SIM_WORLD_NATIVE_READER_RECEIPT_PATH_FD", "1")],
        ));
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
        assert_eq!(super::super::value(&refused, "effects"), "0", "{refused}");
        assert_eq!(fs::read(&name).expect("receipt after refused reader"), done);
        assert_eq!(plain_head(&dir), head);

        let credited = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
        assert_eq!(
            super::super::value(&credited, "tag"),
            "world/deliver-v1",
            "{credited}"
        );
        assert_eq!(super::super::value(&credited, "noop"), "true", "{credited}");
        assert_eq!(super::super::value(&credited, "effects"), "0", "{credited}");
        assert_eq!(
            fs::read(&name).expect("receipt after credited reader"),
            done
        );
        assert_eq!(plain_head(&dir), head);
        println!(
            "ordinary={ordinary} writer={reply} refused_reader={refused} credited_reader={credited} head={head:?}"
        );
        fs::remove_dir_all(dir).expect("scratch");
    }
}

#[test]
fn receipt_write_is_settled_on_its_durable_open_inode() {
    if child_delivery() {
        return;
    }
    let test = test_name("receipt_write_is_settled_on_its_durable_open_inode");
    for denied in [false, true] {
        let dir = super::super::scratch("receipt-write");
        let mut env = vec![
            ("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1"),
            ("SIM_WORLD_NATIVE_LOSE_RECEIPT_WRITE_ACK", "1"),
        ];
        if denied {
            env.push(("SIM_WORLD_NATIVE_READONLY_FINISH_FD", "1"));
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
        if denied {
            assert_unretained(&reply, "receipt write refused");
            assert_eq!(fs::read(&record).expect("pending receipt"), original);
            assert_eq!(super::super::value(&cold, "reason"), "native-uncommitted");
        } else {
            assert_eq!(super::super::value(&reply, "noop"), "false", "{reply}");
            assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        }
        assert_eq!(super::super::value(&cold, "effects"), "0");
        assert_eq!(plain_head(&dir), head);
        println!("receipt write denied={denied} writer={reply} cold={cold} head={head:?}");
        fs::remove_dir_all(dir).expect("scratch");
    }
}
