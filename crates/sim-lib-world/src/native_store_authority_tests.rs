// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::os::unix::fs::PermissionsExt;

#[test]
fn second_law_failure_keeps_the_sealed_law() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") | Some("honest") => {
            let case = std::env::var("SIM_WORLD_NATIVE_CHILD").expect("child");
            super::print_record(&crate::converge::run(&case).expect("case"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::authority::second_law_failure_keeps_the_sealed_law";
    let dir = super::scratch("keep-sealed");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    assert_ne!(super::value(&preserved, "invokes"), "0");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let sealed = fs::read(dir.join("ledger")).expect("restored ledger");
    assert!(contains(&sealed, b"converge-preserve"));
    assert!(!contains(&sealed, b"converge-honest"));
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "invokes"), "0");
    assert_eq!(super::value(&native, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn detached_cleanup_keeps_the_sealed_copy() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") | Some("honest") => {
            let case = std::env::var("SIM_WORLD_NATIVE_CHILD").expect("child");
            super::print_record(&crate::converge::run(&case).expect("case"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::authority::detached_cleanup_keeps_the_sealed_copy";
    let dir = super::scratch("detach-cleanup");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let saved = fs::read(dir.join("ledger")).expect("sealed ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_AFTER_LINE", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    assert!(contains(&saved, b"converge-preserve"));
    assert!(!contains(&saved, b"converge-honest"));
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn lock_generation_mismatch_is_not_zero_work() {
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
        "converge::native_store::tests::authority::lock_generation_mismatch_is_not_zero_work";
    let dir = super::scratch("generation");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let lock_path = dir.join(".lock");
    let inode = fs::metadata(&lock_path).expect("lock").ino();
    let mut replacement = vec![b'a'; 64];
    replacement.push(b'\n');
    if fs::read(&lock_path).expect("generation") == replacement {
        replacement[..64].fill(b'b');
    }
    fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(&lock_path)
        .expect("rewrite")
        .write_all(&replacement)
        .expect("generation");
    assert_eq!(fs::metadata(&lock_path).expect("lock").ino(), inode);
    assert_eq!(
        fs::metadata(&lock_path).expect("lock").permissions().mode() & 0o777,
        0o600
    );
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    assert_eq!(fs::read(dir.join("ledger")).expect("kept"), ledger);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn reader_rechecks_the_lock_after_the_laws() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") | Some("detached") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::authority::reader_rechecks_the_lock_after_the_laws";
    let dir = super::scratch("recheck-lock");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let detached = super::fact(&super::spawn_env(
        &dir,
        "detached",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_AFTER_LAWS", "1")],
    ));
    assert_eq!(super::value(&detached, "reason"), "native-uncommitted");
    assert_eq!(fs::read(dir.join("ledger")).expect("kept"), ledger);
    assert!(dir.join("seal").is_file());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn substituted_directory_is_not_published_when_sync_fails() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("mkdir") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            println!("SUBSTITUTE {}", super::super::published_other());
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::authority::substituted_directory_is_not_published_when_sync_fails";
    let parent = super::scratch("swap-final");
    let state = parent.join("state");
    let output = super::spawn_env(
        &state,
        "mkdir",
        name,
        &[("SIM_WORLD_NATIVE_SWAP_FINAL", "1")],
    );
    let created = super::fact(&output);
    assert_eq!(super::value(&created, "reason"), "native-unretained");
    assert!(!state.exists(), "substitute remained at the final name");
    assert!(output.contains("SUBSTITUTE false"), "{output}");
    let _ = fs::remove_dir_all(parent);
}

#[test]
fn lock_name_is_absent_until_its_mode_is_private() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("stop") | Some("preserve") => {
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
        "converge::native_store::tests::authority::lock_name_is_absent_until_its_mode_is_private";
    let dir = super::scratch("lock-mode");
    let stopped = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "stop")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_LOCK", "1")
        .output()
        .expect("stopped lock");
    assert_eq!(stopped.status.code(), Some(91));
    assert!(!dir.join(".lock").exists());
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    assert_eq!(
        fs::metadata(dir.join(".lock"))
            .expect("lock")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "invokes"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn unsynced_head_is_not_success() {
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
    let name = "converge::native_store::tests::authority::unsynced_head_is_not_success";
    let dir = super::scratch("head-sync");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    assert_ne!(super::value(&preserved, "invokes"), "0");
    let later = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&later, "invokes"), "0");
    assert_eq!(super::value(&later, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}
