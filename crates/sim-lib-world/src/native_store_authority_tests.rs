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
    assert_eq!(
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("head.bak")).expect("copy")
    );
    assert_eq!(
        fs::read(dir.join("seal")).expect("seal"),
        fs::read(dir.join("seal.bak")).expect("copy")
    );
    let again = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_eq!(super::value(&again, "case"), "preserve");
    assert_eq!(super::value(&again, "invokes"), "0");
    assert_eq!(super::value(&again, "effects"), "0");
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "tag"), "world/converge-gap-v1");
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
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
        Some("deliver") => {
            super::print_record(&crate::deliver::catalog("native").expect("deliver"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::authority::reader_rechecks_the_lock_after_the_laws";
    let dir = super::scratch("recheck-lock");
    let delivered = super::fact(&super::spawn(&dir, "deliver", name));
    assert_eq!(super::value(&delivered, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&delivered, "noop"), "false");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let inode = fs::metadata(dir.join(".lock")).expect("lock").ino();
    let detached = super::fact(&super::spawn_env(
        &dir,
        "fixed",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_AFTER_LAWS", "1")],
    ));
    assert_eq!(super::value(&detached, "reason"), "native-uncommitted");
    assert_eq!(fs::read(dir.join("ledger")).expect("kept"), ledger);
    assert!(dir.join("seal").is_file());
    assert_ne!(fs::metadata(dir.join(".lock")).expect("lock").ino(), inode);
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
    super::assert_matching_retained(&dir, "preserve", "converge", name);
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
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_ready_lock_from_a_cooperator_is_kept() {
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
    let name = "converge::native_store::tests::authority::a_ready_lock_from_a_cooperator_is_kept";
    let dir = super::scratch("plant-lock");
    let preserved = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_PLANT_READY_LOCK", "1")],
    ));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let lock = fs::read(dir.join(".lock")).expect("lock");
    let mut expected = vec![b'd'; 64];
    expected.push(b'\n');
    assert_eq!(lock, expected);
    assert!(contains(
        &fs::read(dir.join("ledger")).expect("ledger"),
        &expected[..64]
    ));
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn generation_changed_during_the_read_is_not_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("deliver") => {
            super::print_record(&crate::deliver::catalog("native").expect("deliver"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::authority::generation_changed_during_the_read_is_not_zero_work";
    let dir = super::scratch("generation-read");
    let delivered = super::fact(&super::spawn(&dir, "deliver", name));
    assert_eq!(super::value(&delivered, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&delivered, "noop"), "false");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let inode = fs::metadata(dir.join(".lock")).expect("lock").ino();
    let fixed = super::fact(&super::spawn_env(
        &dir,
        "fixed",
        name,
        &[("SIM_WORLD_NATIVE_REWRITE_GENERATION", "1")],
    ));
    assert_eq!(super::value(&fixed, "reason"), "native-uncommitted");
    assert_eq!(fs::read(dir.join("ledger")).expect("kept"), ledger);
    assert_eq!(fs::metadata(dir.join(".lock")).expect("lock").ino(), inode);
    let mut rewritten = vec![b'c'; 64];
    rewritten.push(b'\n');
    assert_eq!(fs::read(dir.join(".lock")).expect("generation"), rewritten);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_seal_read_failure_keeps_the_committed_law() {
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
    let name =
        "converge::native_store::tests::authority::a_seal_read_failure_keeps_the_committed_law";
    let dir = super::scratch("seal-read");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SEAL_READ", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("ledger")).expect("kept"), ledger);
    assert!(contains(&ledger, b"converge-preserve"));
    assert!(!contains(&ledger, b"converge-honest"));
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn failed_sync_keeps_the_interrupted_publication_id() {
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
    let name = "converge::native_store::tests::authority::failed_sync_keeps_the_interrupted_publication_id";
    let dir = super::scratch("interrupted-id");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let saved = fs::read(dir.join("ledger")).expect("ledger");
    assert_eq!(&saved[..4], b"pub ");
    for pair in [
        ("ledger", "ledger.bak"),
        ("head", "head.bak"),
        ("seal", "seal.bak"),
    ] {
        let destination = dir.join(pair.1);
        fs::copy(dir.join(pair.0), &destination).expect("copy");
        fs::set_permissions(&destination, fs::Permissions::from_mode(0o600)).expect("mode");
    }
    let mut interrupted = saved.clone();
    interrupted[4] = if interrupted[4] == b'a' { b'b' } else { b'a' };
    let ledger = dir.join("ledger");
    fs::write(&ledger, &interrupted).expect("plant");
    fs::set_permissions(&ledger, fs::Permissions::from_mode(0o600)).expect("mode");
    fs::remove_file(dir.join("seal")).expect("unseal");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_LEDGER_DIR_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(&ledger).expect("entry"), interrupted);
    assert_eq!(fs::read(dir.join("ledger.bak")).expect("copy"), saved);
    assert!(!contains(&interrupted, b"converge-honest"));
    super::assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}
