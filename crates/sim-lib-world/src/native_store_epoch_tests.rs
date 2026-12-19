// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};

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
        "preserve",
        true,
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
        Some("post") | Some("recover") | Some("preserve") => {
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
    super::assert_matching_retained(&post_dir, "preserve", "converge", name);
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
        &state, &lock, "converge", "preserve", None
    ));
    fs::rename(dir.join(".lock"), dir.join(".lock-aside")).expect("rename");
    assert!(!super::super::synced_commit(
        &state, &lock, "converge", "preserve", None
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
    let again = super::fact(&super::spawn_rel(&dot, ".", "preserve", name));
    assert_eq!(super::value(&again, "tag"), "world/converge-v1");
    assert_eq!(super::value(&again, "case"), "preserve");
    assert_eq!(
        super::value(&again, "invokes"),
        super::value(&preserved, "invokes")
    );
    assert_eq!(super::value(&again, "effects"), "0");
    let native = super::fact(&super::spawn_rel(&dot, ".", "native", name));
    assert_eq!(super::value(&native, "tag"), "world/converge-v1");
    assert_eq!(super::value(&native, "case"), "native");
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
    let later = super::fact(&super::spawn_rel(&parent, "state", "preserve", name));
    assert_eq!(super::value(&later, "tag"), "world/converge-v1");
    assert_eq!(super::value(&later, "case"), "preserve");
    assert_eq!(
        super::value(&later, "invokes"),
        super::value(&created, "invokes")
    );
    assert_eq!(super::value(&later, "effects"), "0");
    let native = super::fact(&super::spawn_rel(&parent, "state", "native", name));
    assert_eq!(super::value(&native, "tag"), "world/converge-v1");
    assert_eq!(super::value(&native, "case"), "native");
    assert_eq!(super::value(&native, "invokes"), "0");
    assert_eq!(super::value(&native, "effects"), "0");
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

#[test]
fn rejected_publish_windows_leave_no_commit() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("extra") | Some("detach") | Some("after") | Some("restore") | Some("fifo-write")
        | Some("chmod") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("fifo") | Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some("mkdir") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            println!("SUBSTITUTE {}", super::super::published_other());
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::epoch::rejected_publish_windows_leave_no_commit";
    let extra = super::scratch("extra-link");
    fs::write(extra.join("converge-preserve"), b"pending!!\n").expect("pending");
    fs::set_permissions(
        extra.join("converge-preserve"),
        fs::Permissions::from_mode(0o600),
    )
    .expect("mode");
    let linked = super::fact(&super::spawn_env(
        &extra,
        "extra",
        name,
        &[("SIM_WORLD_NATIVE_EXTRA_LINK", "1")],
    ));
    assert_eq!(super::value(&linked, "reason"), "native-unretained");
    let marker = fs::read(extra.join("converge-preserve")).unwrap_or_default();
    assert_ne!(marker, b"committed\n");
    assert_line_absent(&extra);
    let extra_later = super::fact(&super::spawn(&extra, "native", name));
    assert_eq!(super::value(&extra_later, "reason"), "native-uncommitted");

    let detached = super::scratch("detach-lock");
    let detach = super::fact(&super::spawn_env(
        &detached,
        "detach",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_LOCK", "1")],
    ));
    assert_eq!(super::value(&detach, "reason"), "native-unretained");
    assert_line_absent(&detached);
    let detach_later = super::fact(&super::spawn(&detached, "native", name));
    assert_eq!(super::value(&detach_later, "reason"), "native-uncommitted");

    let after = super::scratch("detach-after");
    let published = super::fact(&super::spawn_env(
        &after,
        "after",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_AFTER_LINE", "1")],
    ));
    assert_eq!(super::value(&published, "reason"), "native-unretained");
    let parked = fs::read(after.join("ledger")).unwrap_or_default();
    assert!(
        parked
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve")
    );
    assert!(!after.join("head").exists());
    assert!(!after.join("seal").exists());
    let after_later = super::fact(&super::spawn(&after, "native", name));
    assert_eq!(super::value(&after_later, "reason"), "native-uncommitted");
    assert_eq!(fs::read(after.join("ledger")).unwrap_or_default(), parked);

    let restored = super::scratch("restore-hide");
    fs::write(restored.join("ledger"), b"converge-honest\n").expect("prior");
    fs::set_permissions(restored.join("ledger"), fs::Permissions::from_mode(0o600)).expect("mode");
    let hidden = super::fact(&super::spawn_env(
        &restored,
        "restore",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_LEDGER_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_RESTORE", "1"),
        ],
    ));
    assert_eq!(super::value(&hidden, "reason"), "native-unretained");
    assert_line_absent(&restored);
    let restore_later = super::fact(&super::spawn(&restored, "native", name));
    assert_eq!(super::value(&restore_later, "reason"), "native-uncommitted");

    let fifo = super::scratch("fifo-ledger");
    fs::write(fifo.join(".lock"), b"").expect("lock");
    fs::set_permissions(fifo.join(".lock"), fs::Permissions::from_mode(0o600)).expect("lock");
    let fifo_dir = fs::File::open(&fifo).expect("fifo dir");
    rustix::fs::mkfifoat(&fifo_dir, "ledger", rustix::fs::Mode::from_raw_mode(0o600))
        .expect("fifo");
    let fifo_native = super::fact(&spawn_deadline(&fifo, "fifo", name, &[], 5));
    assert_eq!(super::value(&fifo_native, "reason"), "native-uncommitted");
    assert!(
        fs::metadata(fifo.join("ledger"))
            .expect("fifo")
            .file_type()
            .is_fifo()
    );
    let fifo_write = super::fact(&spawn_deadline(&fifo, "fifo-write", name, &[], 5));
    assert_eq!(super::value(&fifo_write, "reason"), "native-unretained");
    assert!(
        fs::metadata(fifo.join("ledger"))
            .expect("fifo")
            .file_type()
            .is_fifo()
    );

    let parent = super::scratch("mkdir-swap");
    let state = parent.join("state");
    let created_output = super::spawn_env(
        &state,
        "mkdir",
        name,
        &[("SIM_WORLD_NATIVE_REPLACE_MKDIR", "1")],
    );
    let created = super::fact(&created_output);
    assert_eq!(super::value(&created, "reason"), "native-unretained");
    assert!(!state.exists());
    assert!(
        created_output.contains("SUBSTITUTE false"),
        "{created_output}"
    );

    let chmod_dir = super::scratch("chmod-pending");
    fs::write(chmod_dir.join("converge-preserve"), b"pending!!\n").expect("pending");
    fs::set_permissions(
        chmod_dir.join("converge-preserve"),
        fs::Permissions::from_mode(0o600),
    )
    .expect("mode");
    let chmod = super::fact(&super::spawn_env(
        &chmod_dir,
        "chmod",
        name,
        &[("SIM_WORLD_NATIVE_CHMOD_PENDING", "1")],
    ));
    assert_eq!(super::value(&chmod, "reason"), "native-unretained");
    assert_ne!(
        fs::read(chmod_dir.join("converge-preserve")).unwrap_or_default(),
        b"committed\n"
    );
    assert_line_absent(&chmod_dir);
    let chmod_later = super::fact(&super::spawn(&chmod_dir, "native", name));
    assert_eq!(super::value(&chmod_later, "reason"), "native-uncommitted");

    let _ = fs::remove_dir_all(extra);
    let _ = fs::remove_dir_all(detached);
    let _ = fs::remove_dir_all(after);
    let _ = fs::remove_dir_all(restored);
    let _ = fs::remove_dir_all(fifo);
    let _ = fs::remove_dir_all(parent);
    let _ = fs::remove_dir_all(chmod_dir);
}

#[test]
fn stale_head_does_not_accept_a_replayed_ledger() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("commit-a") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("fail-b") => {
            super::print_record(&crate::converge::run("honest").expect("honest"));
            return;
        }
        Some("replay") => {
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
    let name = "converge::native_store::tests::epoch::stale_head_does_not_accept_a_replayed_ledger";
    let dir = super::scratch("stale-head");
    let committed = super::fact(&super::spawn(&dir, "commit-a", name));
    assert_eq!(super::value(&committed, "tag"), "world/converge-v1");
    assert_ne!(super::value(&committed, "invokes"), "0");
    let prior = super::primary_bytes(&dir);
    let wrote = super::fact(&super::spawn_env(
        &dir,
        "fail-b",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_LEDGER_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_RESTORE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_HIDE", "1"),
        ],
    ));
    super::assert_staged_generation(&dir, &prior, &wrote, "fail-b", name);
    let replayed = super::fact(&super::spawn(&dir, "replay", name));
    assert_eq!(super::value(&replayed, "tag"), "world/converge-v1");
    assert_eq!(super::value(&replayed, "case"), "preserve");
    assert_eq!(
        super::value(&replayed, "invokes"),
        super::value(&committed, "invokes")
    );
    assert_eq!(super::value(&replayed, "effects"), "0");
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "tag"), "world/converge-v1");
    assert_eq!(super::value(&native, "case"), "native");
    assert_eq!(super::value(&native, "invokes"), "0");
    assert_eq!(super::value(&native, "effects"), "0");
    let mut mutated = prior.0.clone();
    assert_eq!(&mutated[..4], b"pub ");
    mutated[4] = if mutated[4] == b'a' { b'b' } else { b'a' };
    let ledger = dir.join("ledger");
    fs::write(&ledger, &mutated).expect("plant");
    fs::set_permissions(&ledger, fs::Permissions::from_mode(0o600)).expect("mode");
    fs::remove_file(dir.join("seal")).expect("drop seal");
    for part in ["ledger.bak", "head.bak", "seal.bak"] {
        let path = dir.join(part);
        if path.exists() {
            fs::remove_file(&path).expect("drop backup");
        }
    }
    assert!(dir.join("head").is_file());
    let stale = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&stale, "tag"), "world/converge-v1");
    assert_eq!(super::value(&stale, "case"), "native");
    assert_eq!(super::value(&stale, "invokes"), "0");
    assert_eq!(super::value(&stale, "effects"), "0");
    assert_eq!(fs::read(&ledger).expect("kept"), mutated);
    let kept = super::fact(&super::spawn(&dir, "replay", name));
    assert_eq!(super::value(&kept, "case"), "preserve");
    assert_eq!(
        super::value(&kept, "invokes"),
        super::value(&committed, "invokes")
    );
    assert_eq!(fs::read(&ledger).expect("kept"), mutated);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn empty_ledger_is_not_a_first_write() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("write") => {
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
    let name = "converge::native_store::tests::epoch::empty_ledger_is_not_a_first_write";
    let dir = super::scratch("empty-ledger");
    let ledger = dir.join("ledger");
    fs::write(&ledger, b"").expect("empty");
    fs::set_permissions(&ledger, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn(&dir, "write", name));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(&ledger).expect("ledger"), b"");
    assert!(!dir.join("head").exists());
    assert_ne!(
        fs::read(dir.join("converge-preserve")).unwrap_or_default(),
        b"committed\n"
    );
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn assert_line_absent(dir: &std::path::Path) {
    let ledger = fs::read(dir.join("ledger")).unwrap_or_default();
    assert!(
        !ledger
            .windows(b"converge-preserve".len())
            .any(|window| window == b"converge-preserve")
    );
}

#[test]
fn a_foreign_receipt_fifo_refuses_a_fresh_reader() {
    if let Ok(role) = std::env::var("SIM_WORLD_NATIVE_CHILD") {
        let law = match role.as_str() {
            "native" => "native",
            "fixed" => "native-fixed",
            other => panic!("unexpected child {other}"),
        };
        super::print_record(&crate::deliver::command(&[law.to_owned()]).expect("delivery"));
        return;
    }
    let test =
        "converge::native_store::tests::epoch::a_foreign_receipt_fifo_refuses_a_fresh_reader";
    let dir = super::scratch("foreign-receipt-fifo");
    let writer = super::fact(&super::spawn(&dir, "native", test));
    assert_eq!(super::value(&writer, "tag"), "world/deliver-v1", "{writer}");
    let receipt = dir.join("repair-deliver-native");
    fs::remove_file(&receipt).expect("replace genuine receipt");
    rustix::fs::mkfifoat(
        rustix::fs::CWD,
        &receipt,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )
    .expect("foreign receipt FIFO");
    let reader = super::fact(&spawn_deadline(&dir, "fixed", test, &[], 10));
    assert_eq!(
        super::value(&reader, "reason"),
        "native-uncommitted",
        "{reader}"
    );
    assert_eq!(super::value(&reader, "effects"), "0", "{reader}");
    fs::remove_dir_all(dir).expect("scratch");
}

fn spawn_deadline(
    dir: &std::path::Path,
    role: &str,
    test: &str,
    extra: &[(&str, &str)],
    seconds: u64,
) -> String {
    use std::io::Read;
    let mut command = std::process::Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", role)
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (key, value) in extra {
        command.env(key, value);
    }
    let mut child = command.spawn().expect("child");
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait") {
            break status;
        }
        if start.elapsed() > std::time::Duration::from_secs(seconds) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("child blocked past {seconds}s");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let mut stdout = String::new();
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stdout.take() {
        pipe.read_to_string(&mut stdout).expect("stdout");
    }
    if let Some(mut pipe) = child.stderr.take() {
        pipe.read_to_string(&mut stderr).expect("stderr");
    }
    assert!(status.success(), "child failed\n{stdout}\n{stderr}");
    stdout
}
