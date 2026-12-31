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

#[test]
fn a_split_open_hold_finishes_on_the_original_head() {
    if child_delivery() {
        return;
    }
    let test = test_name("a_split_open_hold_finishes_on_the_original_head");
    let dir = super::super::scratch("split-open");
    let opened = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_unretained(&opened, "open before the split");
    let head = plain_head(&dir);
    let faulted = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLIC_REBIND", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_UNLINK", "1"),
        ],
    ));
    assert_unretained(&faulted, "faulted split open");
    assert_eq!(plain_head(&dir), head, "the fault changed the journal head");
    let (public, hold, public_ino, hold_ino) = repair_names(&dir);
    assert_ne!(public_ino, hold_ino, "the public name and the hold are different inodes");
    assert!(public.starts_with(b"open "), "public={public:?}");
    assert_eq!(public, hold, "both names read the same open");
    assert!(dir.join("repair-deliver-native.hold").exists());
    assert_cold_uncommitted(&dir, &test, "reader before retry");
    assert_eq!(plain_head(&dir), head, "reader left the journal head");
    let writer = super::super::fact(&super::super::spawn(&dir, "native", &test));
    assert_eq!(
        super::super::value(&writer, "tag"),
        "world/deliver-v1",
        "{writer}"
    );
    assert_eq!(super::super::value(&writer, "effects"), "0", "{writer}");
    assert_ne!(super::super::value(&writer, "reason"), "native-unretained", "{writer}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
    assert_eq!(super::super::value(&cold, "tag"), "world/deliver-v1", "{cold}");
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    assert!(!dir.join("repair-deliver-native.hold").exists(), "hold name remains");
    assert_eq!(plain_head(&dir), head, "retry changed the journal head");
    println!("split open faulted={faulted} writer={writer} cold={cold} head={head:?}");
    fs::remove_dir_all(&dir).expect("scratch");
}

#[test]
fn a_failed_hold_unlink_leaves_one_inode_for_the_next_writer() {
    if child_delivery() {
        return;
    }
    let test = test_name("a_failed_hold_unlink_leaves_one_inode_for_the_next_writer");
    let dir = super::super::scratch("same-inode-unlink");
    let opened = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_unretained(&opened, "open before the same-inode unlink");
    let head = plain_head(&dir);
    let faulted = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_UNLINK", "1")],
    ));
    assert_unretained(&faulted, "same inode unlink");
    assert_eq!(plain_head(&dir), head, "the fault changed the journal head");
    let (public, hold, public_ino, hold_ino) = repair_names(&dir);
    assert_eq!(public_ino, hold_ino, "a failed unlink keeps one inode");
    assert!(public.starts_with(b"open "), "public={public:?}");
    assert_eq!(public, hold);
    assert_cold_uncommitted(&dir, &test, "same inode before retry");
    let writer = super::super::fact(&super::super::spawn(&dir, "native", &test));
    assert_eq!(super::super::value(&writer, "tag"), "world/deliver-v1", "{writer}");
    assert_eq!(super::super::value(&writer, "effects"), "0", "{writer}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    assert!(!dir.join("repair-deliver-native.hold").exists());
    assert_eq!(plain_head(&dir), head);
    println!("same inode unlink faulted={faulted} writer={writer} cold={cold}");
    fs::remove_dir_all(&dir).expect("scratch");
}

#[test]
fn a_foreign_hold_stays_unretained() {
    if child_delivery() {
        return;
    }
    let test = test_name("a_foreign_hold_stays_unretained");
    for (label, body) in [("different id", &b"open 2\n"[..]), ("unreadable", &b"nope\n"[..])] {
        let dir = super::super::scratch(&format!("foreign-hold-{label}"));
        let opened = super::super::fact(&super::super::spawn_env(
            &dir,
            "native",
            &test,
            &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
        ));
        assert_unretained(&opened, label);
        let head = plain_head(&dir);
        let faulted = super::super::fact(&super::super::spawn_env(
            &dir,
            "native",
            &test,
            &[
                ("SIM_WORLD_NATIVE_FAIL_PUBLIC_REBIND", "1"),
                ("SIM_WORLD_NATIVE_FAIL_HOLD_UNLINK", "1"),
            ],
        ));
        assert_unretained(&faulted, label);
        assert_eq!(plain_head(&dir), head, "{label} fault changed the journal head");
        let (public, _, public_ino, hold_ino) = repair_names(&dir);
        assert_ne!(public_ino, hold_ino, "{label}");
        fs::write(dir.join("repair-deliver-native.hold"), body).expect("foreign hold");
        let writer = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_unretained(&writer, label);
        assert_cold_uncommitted(&dir, &test, label);
        assert_eq!(fs::read(dir.join("repair-deliver-native")).expect("public"), public);
        assert_eq!(fs::read(dir.join("repair-deliver-native.hold")).expect("hold"), body);
        assert_eq!(plain_head(&dir), head);
        println!("foreign {label} writer={writer}");
        fs::remove_dir_all(&dir).expect("scratch");
    }
}

#[test]
fn a_failed_split_unlink_leaves_both_open_inodes() {
    if child_delivery() {
        return;
    }
    let test = test_name("a_failed_split_unlink_leaves_both_open_inodes");
    let dir = super::super::scratch("split-unlink");
    let opened = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_unretained(&opened, "open before the split");
    let head = plain_head(&dir);
    let faulted = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLIC_REBIND", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_UNLINK", "1"),
        ],
    ));
    assert_unretained(&faulted, "faulted split open");
    assert_eq!(plain_head(&dir), head, "the fault changed the journal head");
    let (public, hold, public_ino, hold_ino) = repair_names(&dir);
    assert_ne!(public_ino, hold_ino, "the split is two inodes");
    assert!(public.starts_with(b"open "), "public={public:?}");
    assert_eq!(public, hold, "both names read the same open");
    let refused = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_UNLINK", "1")],
    ));
    assert_unretained(&refused, "unlink of an existing split");
    assert_eq!(super::super::value(&refused, "effects"), "0", "{refused}");
    let (again_public, again_hold, again_public_ino, again_hold_ino) = repair_names(&dir);
    assert_eq!(again_public, public, "the public body changed");
    assert_eq!(again_hold, hold, "the hold body changed");
    assert_eq!(again_public_ino, public_ino, "the public inode changed");
    assert_eq!(again_hold_ino, hold_ino, "the hold inode changed");
    assert_cold_uncommitted(&dir, &test, "reader after the refused unlink");
    assert_eq!(plain_head(&dir), head, "the refusal changed the journal head");
    let writer = super::super::fact(&super::super::spawn(&dir, "native", &test));
    assert_eq!(super::super::value(&writer, "tag"), "world/deliver-v1", "{writer}");
    assert_eq!(super::super::value(&writer, "effects"), "0", "{writer}");
    assert_ne!(super::super::value(&writer, "reason"), "native-unretained", "{writer}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    assert!(!dir.join("repair-deliver-native.hold").exists(), "hold name remains");
    assert_eq!(plain_head(&dir), head, "retry changed the journal head");
    println!("split unlink refused={refused} writer={writer} cold={cold} head={head:?}");
    fs::remove_dir_all(&dir).expect("scratch");
}

fn repair_names(dir: &std::path::Path) -> (Vec<u8>, Vec<u8>, u64, u64) {
    use std::os::unix::fs::MetadataExt;
    let public = dir.join("repair-deliver-native");
    let hold = dir.join("repair-deliver-native.hold");
    (
        fs::read(&public).expect("public receipt"),
        fs::read(&hold).expect("hold"),
        fs::metadata(&public).expect("public metadata").ino(),
        fs::metadata(&hold).expect("hold metadata").ino(),
    )
}

#[test]
fn only_the_owning_attempt_withdraws_its_open() {
    if child_delivery() {
        return;
    }
    let test = test_name("only_the_owning_attempt_withdraws_its_open");
    let dir = super::super::scratch("own-open");
    // The first writer fails at the finish sync and leaves an
    // open; a faulted retry splits it into two inodes.
    let opened = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_unretained(&opened, "open before the split");
    let head = plain_head(&dir);
    let faulted = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        &test,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLIC_REBIND", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_UNLINK", "1"),
        ],
    ));
    assert_unretained(&faulted, "faulted split open");
    assert_eq!(plain_head(&dir), head, "the fault changed the journal head");
    let (public, _hold, public_ino, hold_ino) = repair_names(&dir);
    assert_ne!(public_ino, hold_ino, "the split is two inodes");
    assert!(public.starts_with(b"open "), "public={public:?}");

    // A foreign open (a different id) reuses the hold name.
    // The foreign attempt must not withdraw or rename it,
    // and the prior commit's head must not move.
    let foreign = b"open 2\n";
    fs::write(dir.join("repair-deliver-native.hold"), foreign).expect("foreign open");
    let attempt = super::super::fact(&super::super::spawn(&dir, "native", &test));
    assert_unretained(&attempt, "foreign attempt withdrew the open");
    assert_eq!(
        fs::read(dir.join("repair-deliver-native.hold")).expect("foreign open kept"),
        foreign,
        "the foreign open was rewritten"
    );
    assert_eq!(
        fs::read(dir.join("repair-deliver-native")).expect("public kept"),
        public,
        "the public open was rewritten"
    );
    assert_eq!(plain_head(&dir), head, "the foreign attempt moved the head");
    assert_cold_uncommitted(&dir, &test, "foreign attempt credited");

    // Healthy control: the owning open (its own body restored
    // to the hold name) settles, the hold is withdrawn, and
    // the fresh reader recovers the prior commit.
    fs::write(dir.join("repair-deliver-native.hold"), &public).expect("own open");
    let settled = super::super::fact(&super::super::spawn(&dir, "native", &test));
    assert_ne!(
        super::super::value(&settled, "reason"),
        "native-unretained",
        "{settled}"
    );
    assert!(!dir.join("repair-deliver-native.hold").exists(), "hold remains");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(plain_head(&dir), head);
    fs::remove_dir_all(dir).expect("scratch");
}

#[test]
fn hold_reads_when_the_repair_name_is_absent() {
    if child_delivery() {
        return;
    }
    let test = test_name("hold_reads_when_the_repair_name_is_absent");
    // A hold present with the repair name absent blocks
    // credit: the attempt refuses, the hold is preserved
    // byte-for-byte, and the cold caller is uncommitted.
    {
        let dir = super::super::scratch("absent-repair-hold");
        let _ = super::super::fact(&super::super::spawn(&dir, "native", &test));
        fs::remove_file(dir.join("deliver-native")).expect("marker");
        let repaired = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_eq!(super::super::value(&repaired, "noop"), "false", "{repaired}");
        fs::remove_dir_all(dir.join("caller")).expect("journal");
        let failed = super::super::fact(&super::super::spawn_env(
            &dir,
            "native",
            &test,
            &[
                ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
                ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
                ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE", "1"),
                ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
                ("SIM_WORLD_NATIVE_FAIL_HOLD_BODY_STAT", "1"),
            ],
        ));
        assert_unretained(&failed, "faulted finish");
        assert!(
            !dir.join("repair-deliver-native").exists(),
            "the public name survived the faulted finish"
        );
        let hold = fs::read(dir.join("repair-deliver-native.hold")).expect("hold");
        assert!(hold.starts_with(b"done "), "hold={hold:?}");
        let attempt = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_unretained(&attempt, "absent repair name ignored the hold");
        assert_eq!(
            fs::read(dir.join("repair-deliver-native.hold")).expect("hold kept"),
            hold,
            "the attempt rewrote the hold"
        );
        assert_cold_uncommitted(&dir, &test, "hold read as absent");
        fs::remove_dir_all(dir).expect("scratch");
    }
    // A backup is credited only with a matching primary
    // head: removing only the primary head (head.bak
    // present) refuses, the head stays absent, and the
    // cold caller is uncommitted.
    {
        let dir = super::super::scratch("absent-repair-backup");
        let _ = super::super::fact(&super::super::spawn(&dir, "native", &test));
        for part in ["ledger", "head", "seal"] {
            fs::copy(dir.join(part), dir.join(format!("{part}.bak"))).expect(part);
        }
        fs::remove_file(dir.join("repair-deliver-native")).expect("repair");
        let head_bak = fs::read(dir.join("head.bak")).expect("head.bak");
        fs::remove_file(dir.join("head")).expect("head");
        let attempt = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_unretained(&attempt, "backup credited without a primary head");
        assert!(!dir.join("head").exists(), "the attempt restored the head from the backup");
        assert_eq!(
            fs::read(dir.join("head.bak")).expect("head.bak kept"),
            head_bak,
            "the attempt consumed the backup"
        );
        assert_cold_uncommitted(&dir, &test, "backup credited without a primary head");
        // Healthy control: the primary head restored from
        // its backup settles the repair.
        fs::copy(dir.join("head.bak"), dir.join("head")).expect("restore head");
        let settled = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_eq!(super::super::value(&settled, "noop"), "false", "{settled}");
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        fs::remove_dir_all(dir).expect("scratch");
    }
}


#[test]
fn reread_after_rival_commits_is_not_credited_to_the_paused_attempt() {
    if child_delivery() {
        return;
    }
    let test = test_name("reread_after_rival_commits_is_not_credited_to_the_paused_attempt");
    let dir = super::super::scratch("reread-rival-commits");
    let mut first = PauseChild::spawn(
        &dir,
        &test,
        "cooperate-finish-arrived-0",
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    );
    first.wait_arrived();
    // The rival publishes and finishes while the first attempt
    // is paused after its own switch.
    let rival = super::super::fact(&super::super::spawn(&dir, "native", &test));
    assert_eq!(super::super::value(&rival, "tag"), "world/deliver-v1", "{rival}");
    assert_eq!(super::super::value(&rival, "noop"), "false", "{rival}");
    assert!(
        fs::read(dir.join("repair-deliver-native"))
            .expect("retained receipt")
            .starts_with(b"done "),
        "the rival did not finish the repair"
    );
    fs::write(dir.join("cooperate-finish-release"), b"1").expect("release first");
    // The first attempt's reread of the record sees the
    // rival's done. It must not credit that commit to
    // itself.
    let reply = super::super::fact(&first.finish());
    assert_eq!(
        super::super::value(&reply, "reason"),
        "native-unretained",
        "{reply}"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
    assert_eq!(super::super::value(&cold, "tag"), "world/deliver-v1", "{cold}");
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    fs::remove_dir_all(dir).expect("scratch");
}
