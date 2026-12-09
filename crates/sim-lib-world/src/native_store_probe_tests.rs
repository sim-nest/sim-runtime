// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

#[test]
fn restored_bytes_survive_a_failed_release() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::probe_tests::restored_bytes_survive_a_failed_release";
    failed_open_write_drops_the_public_name(name);
    failed_restore_retries_the_done(name);
    path_reopen_keeps_the_restored_done(name);
    four_collisions_still_see_the_refusal(name);
    exhausted_probes_keep_the_hold(name);
    same_inode_rename_drops_the_public_name(name);
    mode_zero_hold_cannot_authorize_done(name);
    missing_plain_journal_keeps_the_hold(name);
    zero_byte_read_failure_drops_the_public_name(name);
    reused_pid_probes_belong_to_the_new_attempt(name);
    missing_entropy_leaves_the_marked_leftover(name);
    empty_head_pins_the_existing_done(name);
}

fn missing_entropy_leaves_the_marked_leftover(name: &str) {
    let dir = super::scratch("probe-entropy");
    finished_done(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_PROBE_ENTROPY", "1"),
            ("SIM_WORLD_NATIVE_PLANT_REPEATED_MARK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let mut marked = 0usize;
    let mut others = 0usize;
    for entry in fs::read_dir(&dir).expect("dir") {
        let entry = entry.expect("entry");
        let text = entry.file_name().to_string_lossy().into_owned();
        if text.contains(".link-probe-x1-0") {
            marked += 1;
        } else if text.contains(".link-probe-") {
            others += 1;
        }
    }
    assert_eq!(marked, 1, "the repeated mark was removed");
    assert_eq!(others, 0, "a new probe reused the failed mark");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "{:?}",
        read_repair(&dir)
    );
    assert!(
        hold_bytes(&dir).starts_with(b"done "),
        "{:?}",
        hold_bytes(&dir)
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn zero_byte_read_failure_drops_the_public_name(name: &str) {
    let dir = super::scratch("zero-read");
    finished_done(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE_ZERO", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_READ_ONCE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("repair-deliver-native").exists(),
        "a zero-byte write left the public done: {:?}",
        read_repair(&dir)
    );
    assert!(
        hold_bytes(&dir).starts_with(b"done "),
        "the hold lost the done: {:?}",
        hold_bytes(&dir)
    );
    assert_unsettled(&dir, name);
    let retry = super::fact(&super::spawn(&dir, "native", name));
    assert_ne!(super::value(&retry, "noop"), "true", "{retry}");
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn reused_pid_probes_belong_to_the_new_attempt(name: &str) {
    let dir = super::scratch("probe-mark");
    finished_done(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_PLANT_PID_PROBES", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let mut planted = 0usize;
    let mut fresh = 0usize;
    for entry in fs::read_dir(&dir).expect("dir") {
        let entry = entry.expect("entry");
        let file_name = entry.file_name();
        let text = file_name.to_string_lossy();
        if text.contains(".link-probe-x") {
            fresh += 1;
        } else if text.contains(".link-probe-") {
            planted += 1;
        }
    }
    assert_eq!(planted, 32, "the pid leftovers were reused");
    assert_eq!(fresh, 1, "the new attempt did not keep its own probe");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "{:?}",
        read_repair(&dir)
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn failed_open_write_drops_the_public_name(name: &str) {
    let dir = super::scratch("replace-open");
    finished_done(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_REPLACE_OPEN", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !read_repair(&dir).starts_with(b"done "),
        "a failed open write left the public done: {:?}",
        read_repair(&dir)
    );
    assert!(
        hold_bytes(&dir).starts_with(b"done "),
        "the hold lost the done: {:?}",
        hold_bytes(&dir)
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn failed_restore_retries_the_done(name: &str) {
    let dir = super::scratch("replace-done");
    finished_done(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE_SYNC_ONCE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_REPLACE_DONE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let public = read_repair(&dir);
    let hold = hold_bytes(&dir);
    assert!(
        !public.starts_with(b"open ") && !hold.starts_with(b"open "),
        "a failed rollback left open: public={public:?} hold={hold:?}"
    );
    assert!(
        hold.starts_with(b"done "),
        "the retried restore lost done: public={public:?} hold={hold:?}"
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn path_reopen_keeps_the_restored_done(name: &str) {
    let dir = super::scratch("path-kept");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let opened = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&opened, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "{:?}",
        read_repair(&dir)
    );
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_REPLACE_OPEN", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE_SYNC_ONCE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RENAME", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let public = read_repair(&dir);
    let hold = hold_bytes(&dir);
    assert!(
        public.starts_with(b"done "),
        "path reopen cleared the restored done: public={public:?} hold={hold:?}"
    );
    assert!(
        hold.starts_with(b"open "),
        "the prior open hold was replaced: public={public:?} hold={hold:?}"
    );
    let public_meta = fs::metadata(dir.join("repair-deliver-native")).expect("public");
    let hold_meta = fs::metadata(dir.join("repair-deliver-native.hold")).expect("hold");
    assert_ne!(
        (public_meta.dev(), public_meta.ino()),
        (hold_meta.dev(), hold_meta.ino()),
        "the restored done and the prior open share an inode"
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn four_collisions_still_see_the_refusal(name: &str) {
    let dir = super::scratch("probe-four");
    finished_done(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_EXIST_FOUR", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "four collisions hid the refusal: {:?}",
        read_repair(&dir)
    );
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "the refusal left the hold"
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn exhausted_probes_keep_the_hold(name: &str) {
    let dir = super::scratch("probe-exhaust");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let opened = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&opened, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "{:?}",
        read_repair(&dir)
    );
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_EXIST_EXHAUST", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "exhaustion rewrote the done: {:?}",
        read_repair(&dir)
    );
    assert!(
        hold_bytes(&dir).starts_with(b"open "),
        "exhaustion dropped the held open: {:?}",
        hold_bytes(&dir)
    );
    let public_meta = fs::metadata(dir.join("repair-deliver-native")).expect("public");
    let hold_meta = fs::metadata(dir.join("repair-deliver-native.hold")).expect("hold");
    assert_ne!(
        (public_meta.dev(), public_meta.ino()),
        (hold_meta.dev(), hold_meta.ino()),
        "the published done and the held open share an inode"
    );
    assert_unsettled(&dir, name);
    let retry = super::fact(&super::spawn(&dir, "native", name));
    assert_ne!(super::value(&retry, "noop"), "true", "{retry}");
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn mode_zero_hold_cannot_authorize_done(name: &str) {
    let dir = super::scratch("mode-zero-same");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let opened = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_RESTORE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REOPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&opened, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "{:?}",
        read_repair(&dir)
    );
    assert!(
        hold_bytes(&dir).starts_with(b"open "),
        "the held copy is not open: {:?}",
        hold_bytes(&dir)
    );
    let public_meta = fs::metadata(dir.join("repair-deliver-native")).expect("public");
    let hold_meta = fs::metadata(dir.join("repair-deliver-native.hold")).expect("hold");
    assert_ne!(
        (public_meta.dev(), public_meta.ino()),
        (hold_meta.dev(), hold_meta.ino()),
        "the two open records share an inode"
    );
    // The file stays readable. The mode check is what must refuse it.
    let retry = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_HOLD_MODE_ZERO", "1")],
    ));
    assert_eq!(super::value(&retry, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "mode zero published the done: {:?}",
        read_repair(&dir)
    );
    assert!(
        hold_bytes(&dir).starts_with(b"open "),
        "mode zero dropped the hold: {:?}",
        hold_bytes(&dir)
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn missing_plain_journal_keeps_the_hold(name: &str) {
    let dir = super::scratch("plain-missing");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "{:?}",
        read_repair(&dir)
    );
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "the finished repair left a hold"
    );
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_DROP_PLAIN_JOURNAL", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "a missing journal rewrote the done: {:?}",
        read_repair(&dir)
    );
    let public_meta = fs::metadata(dir.join("repair-deliver-native")).expect("public");
    let hold_meta = fs::metadata(dir.join("repair-deliver-native.hold")).expect("hold");
    assert_eq!(
        (public_meta.dev(), public_meta.ino()),
        (hold_meta.dev(), hold_meta.ino()),
        "finish split the same-inode hold"
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn same_inode_rename_drops_the_public_name(name: &str) {
    let dir = super::scratch("rename-same");
    finished_done(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_BODY_STAT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("repair-deliver-native").exists(),
        "a same-inode rename left the public done"
    );
    assert!(
        hold_bytes(&dir).starts_with(b"done "),
        "the hold lost the done: {:?}",
        hold_bytes(&dir)
    );
    assert_unsettled(&dir, name);
    let _ = fs::remove_dir_all(dir);
}

fn finished_done(dir: &Path, name: &str) {
    deliver(dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        read_repair(dir).starts_with(b"done "),
        "{:?}",
        read_repair(dir)
    );
    fs::remove_dir_all(dir.join("caller")).expect("journal");
}

fn deliver(dir: &Path, name: &str) {
    let first = super::fact(&super::spawn(dir, "native", name));
    assert_eq!(super::value(&first, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&first, "noop"), "false");
}

fn read_repair(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("repair-deliver-native")).unwrap_or_default()
}

fn hold_bytes(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default()
}

fn empty_head_pins_the_existing_done(name: &str) {
    let dir = super::scratch("empty-head");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(read_repair(&dir).starts_with(b"done "));
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "the finished delivery left a hold"
    );
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_DROP_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "the empty head rewrote the done"
    );
    assert!(
        dir.join("repair-deliver-native.hold").exists(),
        "the empty head published without a hold"
    );
    assert_unsettled(&dir, name);
    let recovered = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&recovered, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_lost_plain_journal_is_not_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::probe_tests::a_lost_plain_journal_is_not_zero_work";
    let dir = super::scratch("lost-plain");
    let wrote = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&wrote, "tag"), "world/deliver-v1", "{wrote}");
    assert_eq!(super::value(&wrote, "noop"), "false", "{wrote}");
    assert!(
        !dir.join("repair-deliver-native").exists(),
        "plain delivery left a repair"
    );
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "plain delivery left a hold"
    );
    let replay = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&replay, "tag"), "world/deliver-v1", "{replay}");
    assert_eq!(super::value(&replay, "noop"), "true", "{replay}");
    assert_eq!(super::value(&replay, "reason"), "-", "{replay}");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_DROP_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
        ],
    ));
    assert_eq!(
        super::value(&failed, "tag"),
        "world/deliver-gap-v1",
        "{failed}"
    );
    assert_eq!(
        super::value(&failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "the lost journal did not record open: {:?}",
        read_repair(&dir)
    );
    let journal = dir.join("caller").join("deliver").join("native");
    assert!(journal.is_dir(), "the retry did not publish the journal");
    assert!(
        fs::read_dir(&journal).expect("journal").next().is_some(),
        "the republished journal is empty"
    );
    let cold = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&cold, "tag"), "world/deliver-gap-v1", "{cold}");
    assert_eq!(
        super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    assert_eq!(super::value(&cold, "noop"), "-", "{cold}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_second_journal_is_not_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::probe_tests::an_unreadable_second_journal_is_not_zero_work";
    let dir = super::scratch("lost-second");
    let wrote = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&wrote, "tag"), "world/deliver-v1", "{wrote}");
    assert_eq!(super::value(&wrote, "noop"), "false", "{wrote}");
    assert!(
        !dir.join("repair-deliver-native").exists(),
        "plain delivery left a repair"
    );
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "plain delivery left a hold"
    );
    let replay = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&replay, "tag"), "world/deliver-v1", "{replay}");
    assert_eq!(super::value(&replay, "noop"), "true", "{replay}");
    assert_eq!(super::value(&replay, "reason"), "-", "{replay}");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SECOND_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_DROP_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
        ],
    ));
    assert_eq!(
        super::value(&failed, "tag"),
        "world/deliver-gap-v1",
        "{failed}"
    );
    assert_eq!(
        super::value(&failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "the unreadable sample did not record open: {:?}",
        read_repair(&dir)
    );
    let journal = dir.join("caller").join("deliver").join("native");
    assert!(journal.is_dir(), "the retry did not publish the journal");
    assert!(
        fs::read_dir(&journal).expect("journal").next().is_some(),
        "the republished journal is empty"
    );
    let cold = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&cold, "tag"), "world/deliver-gap-v1", "{cold}");
    assert_eq!(
        super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    assert_eq!(super::value(&cold, "noop"), "-", "{cold}");
    let _ = fs::remove_dir_all(dir);
}

fn assert_unsettled(dir: &Path, name: &str) {
    let fresh = super::fact(&super::spawn(dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
}
