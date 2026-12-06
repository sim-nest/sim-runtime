// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn cold_setuid_marker_and_setgid_directory_stay_uncommitted() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("file") | Some("dir") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::epoch::cold_setuid_marker_and_setgid_directory_stay_uncommitted";
    let file_dir = super::scratch("setuid-file");
    super::write_mode(&file_dir.join("converge-preserve"), 0o4600);
    fs::write(file_dir.join(".lock"), b"").expect("lock");
    fs::set_permissions(file_dir.join(".lock"), fs::Permissions::from_mode(0o600)).expect("lock");
    fs::write(file_dir.join("ledger"), b"converge-preserve\n").expect("ledger");
    fs::set_permissions(file_dir.join("ledger"), fs::Permissions::from_mode(0o600))
        .expect("ledger");
    let file_line = super::fact(&super::spawn(&file_dir, "file", name));
    assert_eq!(super::value(&file_line, "reason"), "native-uncommitted");
    let marker = file_dir.join("converge-preserve");
    assert_eq!(fs::read(&marker).expect("marker"), b"committed\n");
    assert_eq!(
        fs::metadata(&marker).expect("meta").permissions().mode() & 0o7777,
        0o4600
    );
    let dir = super::scratch("setgid-dir");
    super::write_mode(&dir.join("converge-preserve"), 0o600);
    fs::write(dir.join("ledger"), b"converge-preserve\n").expect("ledger");
    fs::set_permissions(dir.join("ledger"), fs::Permissions::from_mode(0o600)).expect("ledger");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o2700)).expect("dir mode");
    let dir_line = super::fact(&super::spawn(&dir, "dir", name));
    assert_eq!(super::value(&dir_line, "reason"), "native-uncommitted");
    assert_eq!(
        fs::metadata(&dir).expect("meta").permissions().mode() & 0o7777,
        0o2700
    );
    let _ = fs::remove_dir_all(file_dir);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_oversized_marker_is_not_truncated() {
    let dir = super::scratch("oversize");
    let marker = dir.join("converge-preserve");
    fs::write(&marker, b"committed\nOVERSIZE").expect("marker");
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).expect("mode");
    assert!(!super::super::note_at(
        super::super::Place::Dir(dir.clone()),
        "converge",
        "preserve"
    ));
    assert_eq!(fs::read(&marker).expect("marker"), b"committed\nOVERSIZE");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_marker_sync_failure_publishes_no_commit() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("fail") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some("post") | Some("recover") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::epoch::cold_marker_sync_failure_publishes_no_commit";
    let failed_dir = super::scratch("marker-sync");
    let failed = super::fact(&super::spawn_env(
        &failed_dir,
        "fail",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_MARKER_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!failed_dir.join("converge-preserve").exists());
    for entry in fs::read_dir(&failed_dir).expect("dir").flatten() {
        if let Ok(bytes) = fs::read(entry.path()) {
            assert_ne!(bytes, b"committed\n", "{}", entry.path().display());
        }
    }
    let native = super::fact(&super::spawn(&failed_dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let post_dir = super::scratch("post-sync");
    let post = super::fact(&super::spawn_env(
        &post_dir,
        "post",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_POST_SYNC", "1")],
    ));
    assert_eq!(super::value(&post, "reason"), "native-unretained");
    let ledger_bytes = fs::read(post_dir.join("ledger")).unwrap_or_default();
    assert!(
        !ledger_bytes
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve")
    );
    let native = super::fact(&super::spawn(&post_dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let recovered = super::fact(&super::spawn(&post_dir, "recover", name));
    assert_eq!(super::value(&recovered, "tag"), "world/converge-v1");
    assert_ne!(super::value(&recovered, "invokes"), "0");
    let later = super::fact(&super::spawn(&post_dir, "native", name));
    assert_eq!(super::value(&later, "invokes"), "0");
    assert_eq!(super::value(&later, "effects"), "0");
    let _ = fs::remove_dir_all(failed_dir);
    let _ = fs::remove_dir_all(post_dir);
}

#[test]
fn renamed_lock_is_not_a_retained_commit() {
    let dir = super::scratch("detached-lock");
    super::write_mode(&dir.join("converge-preserve"), 0o600);
    let state = super::super::open_state(&dir, false).expect("state");
    let lock = super::super::lock_file(&state, true).expect("lock");
    assert!(super::super::commit::publish_ledger_line(
        &state, "converge", "preserve"
    ));
    assert!(super::super::synced_commit(
        &state, &lock, "converge", "preserve"
    ));
    fs::rename(dir.join(".lock"), dir.join(".lock-aside")).expect("rename");
    assert!(!super::super::synced_commit(
        &state, &lock, "converge", "preserve"
    ));
    assert!(!dir.join(".lock").exists());
    assert_eq!(
        fs::read(dir.join("converge-preserve")).expect("marker"),
        b"committed\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_relative_directories_retain_across_processes() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::epoch::cold_relative_directories_retain_across_processes";
    let dot = super::scratch("dot");
    let preserved = super::fact(&super::spawn_rel(&dot, ".", "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    assert_ne!(super::value(&preserved, "invokes"), "0");
    assert_eq!(
        fs::read(dot.join("converge-preserve")).expect("dot marker"),
        b"committed\n"
    );
    let native = super::fact(&super::spawn_rel(&dot, ".", "native", name));
    assert_eq!(super::value(&native, "invokes"), "0");
    assert_eq!(super::value(&native, "effects"), "0");
    let parent = super::scratch("relative");
    let created = super::fact(&super::spawn_rel(&parent, "state", "preserve", name));
    assert_eq!(super::value(&created, "tag"), "world/converge-v1");
    let state = parent.join("state");
    assert_eq!(
        fs::metadata(&state).expect("state").permissions().mode() & 0o7777,
        0o700
    );
    assert_eq!(
        fs::read(state.join("converge-preserve")).expect("marker"),
        b"committed\n"
    );
    let later = super::fact(&super::spawn_rel(&parent, "state", "native", name));
    assert_eq!(super::value(&later, "invokes"), "0");
    assert_eq!(super::value(&later, "effects"), "0");
    let names = fs::read_dir(&parent).expect("parent").flatten().count();
    assert_eq!(names, 1);
    let _ = fs::remove_dir_all(dot);
    let _ = fs::remove_dir_all(parent);
}

#[test]
fn ledger_publish_failure_keeps_the_line_unreadable() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("ledger") | Some("stale") | Some("exit") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name =
        "converge::native_store::tests::epoch::ledger_publish_failure_keeps_the_line_unreadable";
    let dir = super::scratch("ledger-sync");
    fs::write(dir.join("ledger"), b"converge-honest\n").expect("prior");
    fs::set_permissions(dir.join("ledger"), fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "ledger",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_LEDGER_DIR_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let ledger = fs::read(dir.join("ledger")).unwrap_or_default();
    assert!(
        ledger
            .windows(b"converge-honest".len())
            .any(|window| window == b"converge-honest")
    );
    assert!(
        !ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve")
    );
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");

    let stale = super::scratch("stale-line");
    fs::write(stale.join("ledger"), b"converge-preserve\n").expect("stale");
    fs::set_permissions(stale.join("ledger"), fs::Permissions::from_mode(0o600)).expect("mode");
    let hidden = super::fact(&super::spawn_env(
        &stale,
        "stale",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_MARKER_DIR_SYNC", "1")],
    ));
    assert_eq!(super::value(&hidden, "reason"), "native-unretained");
    let stale_ledger = fs::read(stale.join("ledger")).unwrap_or_default();
    let stale_marker = fs::read(stale.join("converge-preserve")).unwrap_or_default();
    if stale_marker == b"committed\n" {
        assert!(
            !stale_ledger
                .windows(b"converge-preserve".len())
                .any(|window| window == b"converge-preserve")
        );
    }
    let later = super::fact(&super::spawn(&stale, "native", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");

    let exited = super::scratch("exit-before-rename");
    let output = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "exit")
        .env("SIM_WORLD_NATIVE_DIR", &exited)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_LEDGER", "1")
        .output()
        .expect("exit child");
    assert_eq!(output.status.code(), Some(91));
    let exited_ledger = fs::read(exited.join("ledger")).unwrap_or_default();
    assert!(
        !exited_ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve")
    );
    let after = super::fact(&super::spawn(&exited, "native", name));
    assert_eq!(super::value(&after, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(stale);
    let _ = fs::remove_dir_all(exited);
}
