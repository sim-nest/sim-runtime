// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

#[test]
fn a_journal_head_switches_after_the_generation_is_durable() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("admit") => {
            super::print_record(&crate::recover::run("admit").expect("admit"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::switch_tests::a_journal_head_switches_after_the_generation_is_durable";
    switch_before_journal_keeps_the_delivery(name);
    switched_operation_is_recognized(name);
    missed_cleanup_keeps_open_when_the_seal_is_unreadable(name);
    both_done_rewrites_leave_the_record_unreadable(name);
    failed_mode_stat_is_unreadable(name);
    unconfirmed_release_keeps_the_hold(name);
    held_name_blocks_recreation(name);
    mode_zero_hold_blocks_the_next_id(name);
    confirmed_unlink_agrees_with_the_reader(name);
    landed_rename_keeps_the_done(name);
    failed_body_sync_restores_the_done(name);
    one_failed_sync_keeps_the_restored_done(name);
    failed_lookup_keeps_the_only_done(name);
    stale_probe_name_still_sees_the_refusal(name);
}

fn switch_before_journal_keeps_the_delivery(name: &str) {
    let dir = super::scratch("switch-before");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    let stopped = child(
        &dir,
        name,
        "preserve",
        Some("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH"),
    );
    assert_eq!(stopped, 91);
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fresh, "noop"), "true");
    let admitted = child(
        &dir,
        name,
        "admit",
        Some("SIM_WORLD_NATIVE_EXIT_BEFORE_SWITCH"),
    );
    assert_eq!(admitted, 91);
    assert_eq!(snapshot(&dir), committed, "admit replaced the generation");
    let still = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&still, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn switched_operation_is_recognized(name: &str) {
    let dir = super::scratch("switch-recognized");
    deliver(&dir, name);
    let committed = snapshot(&dir);
    assert_eq!(child(&dir, name, "preserve", None), 0);
    assert_eq!(
        snapshot(&dir),
        committed,
        "preserve replaced the generation"
    );
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "invokes"), "0");
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let lost = super::scratch("switch-lost-ack");
    deliver(&lost, name);
    let lost_committed = snapshot(&lost);
    assert_eq!(
        child(
            &lost,
            name,
            "preserve",
            Some("SIM_WORLD_NATIVE_EXIT_AFTER_SWITCH")
        ),
        91
    );
    assert_eq!(snapshot(&lost), lost_committed, "the switch replaced A");
    let seen = super::fact(&super::spawn(&lost, "preserve", name));
    assert_eq!(super::value(&seen, "invokes"), "0");
    let still = super::fact(&super::spawn(&lost, "fixed", name));
    assert_eq!(super::value(&still, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(lost);
}

fn missed_cleanup_keeps_open_when_the_seal_is_unreadable(name: &str) {
    let dir = super::scratch("switch-miss-seal");
    deliver(&dir, name);
    for part in ["ledger", "head", "seal"] {
        fs::copy(dir.join(part), dir.join(format!("{part}.bak"))).expect(part);
    }
    let journal = dir.join("caller/deliver/native");
    fs::remove_dir_all(&journal).expect("journal");
    fs::create_dir_all(&journal).expect("empty journal");
    fs::set_permissions(&journal, fs::Permissions::from_mode(0o700)).expect("mode");
    fs::set_permissions(dir.join("seal"), fs::Permissions::from_mode(0o000)).expect("seal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_CLEANUP_LEDGER", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let _ = fs::set_permissions(dir.join("seal"), fs::Permissions::from_mode(0o600));
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a missed cleanup read removed open while the primary seal was unreadable"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn both_done_rewrites_leave_the_record_unreadable(name: &str) {
    let dir = super::scratch("switch-both-rewrites");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    let prior = read_repair(&dir);
    assert!(prior.starts_with(b"done "), "repair did not finish");
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !dir.join("repair-deliver-native").exists(),
        "both failed rewrites left done visible"
    );
    assert_eq!(
        fs::read(dir.join("repair-deliver-native.hold")).expect("hold"),
        prior,
        "the hold lost the original done"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn failed_mode_stat_is_unreadable(name: &str) {
    let dir = super::scratch("mode-stat");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    let done = read_repair(&dir);
    assert!(done.starts_with(b"done "), "{done:?}");
    assert!(!dir.join("repair-deliver-native.hold").exists());
    let settled = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&settled, "noop"), "true", "{settled}");
    let fresh = super::fact(&super::spawn_env(
        &dir,
        "fixed",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_RECORD_STAT", "1")],
    ));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    assert_eq!(read_repair(&dir), done, "the reader rewrote the done");
    let _ = fs::remove_dir_all(dir);
}

fn child(dir: &Path, name: &str, role: &str, stop: Option<&str>) -> i32 {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", role)
        .env("SIM_WORLD_NATIVE_DIR", dir);
    if let Some(stop) = stop {
        command.env(stop, "1");
    }
    command.output().expect("child").status.code().unwrap_or(1)
}

fn deliver(dir: &Path, name: &str) {
    let first = super::fact(&super::spawn(dir, "native", name));
    assert_eq!(super::value(&first, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&first, "noop"), "false");
}

fn read_repair(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("repair-deliver-native")).unwrap_or_default()
}

fn unconfirmed_release_keeps_the_hold(name: &str) {
    let dir = super::scratch("release-order");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(read_repair(&dir).starts_with(b"done "));
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RENAME", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_TRUNCATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_MODE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"done "),
        "the failed release hid the done"
    );
    assert!(
        dir.join("repair-deliver-native.hold").is_file(),
        "the unconfirmed release dropped the hold"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn held_name_blocks_recreation(name: &str) {
    let dir = super::scratch("held-append");
    let hold = move_done_onto_hold(&dir, name);
    assert!(dir.join(".lock").is_file(), "the writer left no lock");
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let before = journal_bytes(&dir);
    let failed = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(journal_bytes(&dir), before, "the journal changed");
    assert_eq!(
        fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default(),
        hold
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn mode_zero_hold_blocks_the_next_id(name: &str) {
    let dir = super::scratch("mode-zero-hold");
    let hold = move_done_onto_hold(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_HOLD_MODE_ZERO", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        !read_repair(&dir).starts_with(b"open "),
        "a mode-zero hold authorized {:?}",
        read_repair(&dir)
    );
    assert_eq!(
        fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default(),
        hold
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn move_done_onto_hold(dir: &Path, name: &str) -> Vec<u8> {
    deliver(dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let opened = super::fact(&super::spawn_env(
        dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&opened, "reason"), "native-unretained");
    assert!(read_repair(dir).starts_with(b"open "));
    let moved = super::fact(&super::spawn_env(
        dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&moved, "reason"), "native-unretained");
    let hold = fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default();
    assert!(hold.starts_with(b"done "), "held done lost: {hold:?}");
    assert!(
        !read_repair(dir).starts_with(b"done "),
        "the public name kept the done"
    );
    hold
}

fn confirmed_unlink_agrees_with_the_reader(name: &str) {
    let dir = super::scratch("unlink-lookup");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(read_repair(&dir).starts_with(b"done "));
    assert!(!dir.join("repair-deliver-native.hold").exists());
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let again = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HOLD_GONE", "1")],
    ));
    assert_ne!(
        super::value(&again, "reason"),
        "native-unretained",
        "{again}"
    );
    assert_eq!(super::value(&again, "noop"), "false", "{again}");
    assert!(read_repair(&dir).starts_with(b"done "), "the done was lost");
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "the confirmed unlink left the hold"
    );
    assert!(!dir.join("repair-deliver-native.link-probe").exists());
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn landed_rename_keeps_the_done(name: &str) {
    let dir = super::scratch("rename-sync");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let opened = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1")],
    ));
    assert_eq!(super::value(&opened, "reason"), "native-unretained");
    assert!(read_repair(&dir).starts_with(b"open "));
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RENAME_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let hold = fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default();
    assert!(
        hold.starts_with(b"done ") && !hold.is_empty(),
        "the landed rename erased the done: {hold:?}"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn failed_body_sync_restores_the_done(name: &str) {
    let dir = super::scratch("body-sync");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(read_repair(&dir).starts_with(b"done "));
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let hold = fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default();
    let public = read_repair(&dir);
    assert!(
        hold.starts_with(b"done ") || public.starts_with(b"done "),
        "the failed sync left no done: public={public:?} hold={hold:?}"
    );
    assert!(
        !public.starts_with(b"open ") && !hold.starts_with(b"open "),
        "open became the saved body: public={public:?} hold={hold:?}"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn one_failed_sync_keeps_the_restored_done(name: &str) {
    let dir = super::scratch("sync-once");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(read_repair(&dir).starts_with(b"done "));
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE_SYNC_ONCE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let public = read_repair(&dir);
    let hold = fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default();
    assert!(
        hold.starts_with(b"done ") && !public.starts_with(b"open "),
        "the next sync replaced the restored done: public={public:?} hold={hold:?}"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn failed_lookup_keeps_the_only_done(name: &str) {
    let dir = super::scratch("body-stat");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(read_repair(&dir).starts_with(b"done "));
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RENAME", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_BODY_STAT", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let public = read_repair(&dir);
    let hold = fs::read(dir.join("repair-deliver-native.hold")).unwrap_or_default();
    assert!(
        public.starts_with(b"done ") && hold.starts_with(b"done "),
        "a failed lookup cleared the only done: public={public:?} hold={hold:?}"
    );
    let mode = fs::metadata(dir.join("repair-deliver-native"))
        .expect("public")
        .permissions()
        .mode()
        & 0o777;
    assert_ne!(mode, 0, "a failed lookup hid the done");
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn stale_probe_name_still_sees_the_refusal(name: &str) {
    let dir = super::scratch("probe-exist");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(read_repair(&dir).starts_with(b"done "));
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_EXIST", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        read_repair(&dir).starts_with(b"open "),
        "a stale probe name hid the hard-link refusal: {:?}",
        read_repair(&dir)
    );
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "the refusal left the hold"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_ne!(super::value(&fresh, "noop"), "true", "{fresh}");
    let _ = fs::remove_dir_all(dir);
}

fn journal_bytes(dir: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    walk(&dir.join("caller"), &mut out);
    out
}

fn walk(dir: &Path, out: &mut Vec<u8>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            walk(&path, out);
        } else if let Ok(bytes) = fs::read(&path) {
            out.extend(bytes);
        }
    }
}

#[test]
fn fresh_delivery_selects_its_staged_generation() {
    let name = "converge::native_store::tests::switch_tests::a_journal_head_switches_after_the_generation_is_durable";
    let alone = super::scratch("order-native");
    let native = super::fact(&super::spawn(&alone, "native", name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    let committed = snapshot(&alone);
    let staged = staged_names(&alone);
    let repeated = super::fact(&super::spawn(&alone, "native", name));
    assert_eq!(super::value(&repeated, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&repeated, "noop"), "false");
    assert_eq!(snapshot(&alone), committed);
    assert_eq!(staged_names(&alone), staged);
    let fixed = super::fact(&super::spawn(&alone, "fixed", name));
    assert_eq!(super::value(&fixed, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fixed, "noop"), "true");
    assert_eq!(snapshot(&alone), committed);
    let _ = fs::remove_dir_all(alone);

    let shared = super::scratch("order-preserve");
    let preserve = super::fact(&super::spawn(&shared, "preserve", name));
    assert_eq!(super::value(&preserve, "tag"), "world/converge-v1");
    assert_ne!(super::value(&preserve, "invokes"), "0");
    let committed = snapshot(&shared);
    let native = super::fact(&super::spawn(&shared, "native", name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    assert_eq!(snapshot(&shared), committed);
    let staged = staged_names(&shared);
    assert_eq!(staged.len(), 1);
    let repeated = super::fact(&super::spawn(&shared, "native", name));
    assert_eq!(super::value(&repeated, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&repeated, "noop"), "false");
    assert_eq!(snapshot(&shared), committed);
    assert_eq!(staged_names(&shared), staged);
    assert!(read_repair(&shared).starts_with(b"done "));
    let fixed = super::fact(&super::spawn(&shared, "fixed", name));
    assert_eq!(super::value(&fixed, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fixed, "noop"), "true");
    assert_eq!(snapshot(&shared), committed);
    assert_eq!(staged_names(&shared), staged);
    let again = super::fact(&super::spawn(&shared, "preserve", name));
    assert_eq!(super::value(&again, "invokes"), "0");
    assert_eq!(snapshot(&shared), committed);
    let _ = fs::remove_dir_all(shared);
}

fn staged_names(dir: &Path) -> Vec<String> {
    let mut names = fs::read_dir(dir)
        .expect("store")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".n."))
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn snapshot(dir: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (
        fs::read(dir.join("ledger")).unwrap_or_default(),
        fs::read(dir.join("head")).unwrap_or_default(),
        fs::read(dir.join("seal")).unwrap_or_default(),
    )
}
