// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sim_kernel::Datum;

#[path = "native_store_authority_tests.rs"]
mod authority;

#[path = "native_store_caller_tests.rs"]
mod caller;

#[path = "native_store_confirm_tests.rs"]
mod confirm;

#[path = "native_store_receipt_tests.rs"]
mod receipt;

#[path = "native_store_withdraw_tests.rs"]
mod withdraw;

#[path = "native_store_epoch_tests.rs"]
mod epoch;

#[path = "native_store_install_tests.rs"]
mod install;

#[path = "native_store_removal_tests.rs"]
mod removal;

#[path = "native_store_repair_tests.rs"]
mod repair;

#[path = "native_store_repair_more_tests.rs"]
mod repair_more;

#[path = "native_store_decision_tests.rs"]
mod decision;

#[path = "native_store_switch_tests.rs"]
mod switch_tests;

#[path = "native_store_probe_tests.rs"]
mod probe_tests;

#[path = "native_store_reject_tests.rs"]
mod reject_tests;

#[path = "native_store_generation_tests.rs"]
mod generation_tests;

#[test]
fn an_empty_home_does_not_report_retention() {
    assert!(matches!(
        super::place_from(None, None, false),
        super::Place::Unavailable
    ));
    assert!(matches!(
        super::place_from(None, Some(OsStr::new("")), false),
        super::Place::Unavailable
    ));
    assert!(!super::note_at(
        super::Place::Unavailable,
        "converge",
        "preserve",
        true,
    ));
    assert!(super::note_at(
        super::Place::MemoryOnly,
        "converge",
        "preserve",
        true,
    ));
    assert!(!super::note_at(
        super::Place::MemoryOnly,
        "converge",
        "bogus",
        true,
    ));
}

#[test]
fn cold_matching_converge_commit_is_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("converge");
    let name = "converge::native_store::tests::cold_matching_converge_commit_is_zero_work";
    let preserved = spawn(&dir, "preserve", name);
    let preserve_line = fact(&preserved);
    assert_eq!(value(&preserve_line, "tag"), "world/converge-v1");
    assert_ne!(value(&preserve_line, "invokes"), "0");
    assert_eq!(
        fs::read(dir.join("converge-preserve")).expect("marker"),
        b"committed\n"
    );
    assert_matching_retained(&dir, "preserve", "converge", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_matching_recover_commit_is_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("admit") => {
            print_record(&crate::recover::run("admit").expect("admit"));
            return;
        }
        Some("native") => {
            print_record(&crate::recover::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("recover");
    let name = "converge::native_store::tests::cold_matching_recover_commit_is_zero_work";
    let admit_line = fact(&spawn(&dir, "admit", name));
    assert_eq!(value(&admit_line, "tag"), "world/recover-v1");
    assert_ne!(value(&admit_line, "invokes"), "0");
    assert_matching_retained(&dir, "admit", "recover", name);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_deliver_fixed_is_zero_work_in_a_later_process() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            print_record(&crate::deliver::catalog("native").expect("native delivery"));
            return;
        }
        Some("fixed") => {
            print_record(&crate::deliver::catalog("native-fixed").expect("fixed delivery"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("deliver");
    let name = "converge::native_store::tests::cold_deliver_fixed_is_zero_work_in_a_later_process";
    let first_line = fact(&spawn(&dir, "native", name));
    assert_eq!(value(&first_line, "tag"), "world/deliver-v1");
    assert_eq!(value(&first_line, "realization"), "native");
    assert_eq!(value(&first_line, "noop"), "false");
    let second_line = fact(&spawn(&dir, "fixed", name));
    assert_eq!(value(&second_line, "tag"), "world/deliver-v1");
    assert_eq!(value(&second_line, "realization"), "native");
    assert_eq!(value(&second_line, "noop"), "true");
    assert_eq!(value(&second_line, "effects"), "0");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_early_native_writes_nothing() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("early") => {
            print_record(&crate::converge::run("native").expect("early native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("early");
    let early = spawn(
        &dir,
        "early",
        "converge::native_store::tests::cold_early_native_writes_nothing",
    );
    let line = fact(&early);
    assert_eq!(value(&line, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&line, "reason"), "native-uncommitted");
    let entries = fs::read_dir(&dir).expect("dir").flatten().count();
    assert_eq!(entries, 0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_writable_directory_does_not_unlock_native() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("writable");
    let name = "converge::native_store::tests::cold_writable_directory_does_not_unlock_native";
    let preserved = fact(&spawn(&dir, "preserve", name));
    assert_eq!(value(&preserved, "tag"), "world/converge-v1");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).expect("mode");
    let native = fact(&spawn(&dir, "native", name));
    assert_eq!(value(&native, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_symlinked_directory_does_not_unlock_native() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("linked-target");
    let name = "converge::native_store::tests::cold_symlinked_directory_does_not_unlock_native";
    assert_eq!(
        value(&fact(&spawn(&dir, "preserve", name)), "tag"),
        "world/converge-v1"
    );
    let link_dir = scratch("linked-parent");
    let link = link_dir.join("state");
    symlink(&dir, &link).expect("symlink");
    let native = fact(&spawn(&link, "native", name));
    assert_eq!(value(&native, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(link_dir);
}

#[test]
fn cold_unknown_law_does_not_unlock_native() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("unknown");
    write_private(&dir.join("converge-bogus"));
    write_private(&dir.join("converge-memory-race"));
    let marker = dir.join("real-marker");
    write_private(&marker);
    symlink(&marker, dir.join("converge-honest")).expect("symlink");
    let native = fact(&spawn(
        &dir,
        "native",
        "converge::native_store::tests::cold_unknown_law_does_not_unlock_native",
    ));
    assert_eq!(value(&native, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_failed_sync_leaves_no_marker() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("fail") => {
            print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("sync");
    let name = "converge::native_store::tests::cold_failed_sync_leaves_no_marker";
    let failed = fact(&spawn_env(
        &dir,
        "fail",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SYNC", "1")],
    ));
    assert_eq!(value(&failed, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("converge-preserve").exists());
    let native = fact(&spawn(&dir, "native", name));
    assert_eq!(value(&native, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_planted_temp_symlink_is_not_truncated() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("plant") => {
            let dir = PathBuf::from(std::env::var_os("SIM_WORLD_NATIVE_DIR").expect("dir"));
            let sentinel = dir.join("sentinel");
            fs::write(&sentinel, b"kept").expect("sentinel");
            symlink(&sentinel, dir.join(".converge-preserve.tmp")).expect("symlink");
            print_record(&crate::converge::run("preserve").expect("preserve"));
            let kept = fs::read(&sentinel).ok().as_deref() == Some(b"kept");
            println!("SENTINEL {kept}");
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("plant");
    let output = spawn(
        &dir,
        "plant",
        "converge::native_store::tests::a_planted_temp_symlink_is_not_truncated",
    );
    let line = fact(&output);
    assert_eq!(value(&line, "tag"), "world/converge-v1");
    assert_ne!(value(&line, "invokes"), "0");
    assert!(output.contains("SENTINEL true"), "{output}");
    assert_eq!(
        fs::read(dir.join("converge-preserve")).expect("marker"),
        b"committed\n"
    );
    assert_eq!(fs::read(dir.join("sentinel")).expect("sentinel"), b"kept");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_planted_commit_does_not_unlock_native() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("planted");
    write_mode(&dir.join("converge-preserve"), 0o600);
    let native = fact(&spawn(
        &dir,
        "native",
        "converge::native_store::tests::cold_planted_commit_does_not_unlock_native",
    ));
    assert_eq!(value(&native, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&native, "reason"), "native-uncommitted");
    assert_eq!(
        fs::read(dir.join("converge-preserve")).expect("planted"),
        b"committed\n"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_loose_marker_is_not_replaced() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("loose");
    let marker = dir.join("converge-preserve");
    write_mode(&marker, 0o644);
    let line = fact(&spawn(
        &dir,
        "preserve",
        "converge::native_store::tests::cold_loose_marker_is_not_replaced",
    ));
    assert_eq!(value(&line, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&line, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("marker"), b"committed\n");
    assert_eq!(
        fs::metadata(&marker).expect("meta").permissions().mode() & 0o777,
        0o644
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_symlink_marker_is_not_replaced() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("symlink-marker");
    let sentinel = dir.join("sentinel");
    fs::write(&sentinel, b"kept").expect("sentinel");
    symlink(&sentinel, dir.join("converge-preserve")).expect("symlink");
    let line = fact(&spawn(
        &dir,
        "preserve",
        "converge::native_store::tests::cold_symlink_marker_is_not_replaced",
    ));
    assert_eq!(value(&line, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&line, "reason"), "native-unretained");
    assert_eq!(fs::read(&sentinel).expect("sentinel"), b"kept");
    assert!(
        fs::symlink_metadata(dir.join("converge-preserve"))
            .expect("link")
            .file_type()
            .is_symlink()
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn cold_failed_sync_creates_no_directory() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("fail") => {
            print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let parent = scratch("create-parent");
    let missing = parent.join("state");
    let line = fact(&spawn_env(
        &missing,
        "fail",
        "converge::native_store::tests::cold_failed_sync_creates_no_directory",
        &[("SIM_WORLD_NATIVE_FAIL_SYNC", "1")],
    ));
    assert_eq!(value(&line, "tag"), "world/converge-gap-v1");
    assert_eq!(value(&line, "reason"), "native-unretained");
    assert!(!missing.exists());
    let left = fs::read_dir(&parent).expect("parent").flatten().count();
    assert_eq!(left, 0);
    let _ = fs::remove_dir_all(parent);
}

#[test]
fn empty_present_ledger_is_not_a_restored_absence() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("fail") => {
            print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let dir = scratch("empty-restore");
    let name = "converge::native_store::tests::empty_present_ledger_is_not_a_restored_absence";
    let failed = fact(&spawn_env(
        &dir,
        "fail",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_LEDGER_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_PLANT_EMPTY", "1"),
        ],
    ));
    assert_eq!(value(&failed, "reason"), "native-unretained");
    assert_eq!(
        fs::read(dir.join(".planted")).expect("planted"),
        b"planted\n"
    );
    assert!(!dir.join("ledger").exists());
    assert!(!dir.join("head").exists());
    let native = fact(&spawn(&dir, "native", name));
    assert_eq!(value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn exclusive_collision_keeps_the_existing_file() {
    let dir = scratch("collision");
    let name = ".converge-preserve.occupied";
    let path = dir.join(name);
    fs::write(&path, b"kept").expect("sentinel");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("mode");
    let state = super::open_state(&dir, false).expect("state");
    assert!(super::exclusive_create(&state, name).is_none());
    assert_eq!(fs::read(&path).expect("sentinel"), b"kept");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_trailing_slash_on_a_symlink_is_not_a_state_directory() {
    let dir = scratch("slash-real");
    let parent = scratch("slash-link");
    let link = parent.join("state");
    symlink(&dir, &link).expect("symlink");
    let mut slashed = link.into_os_string();
    slashed.push("/");
    assert!(!super::note_at(
        super::Place::Dir(PathBuf::from(slashed)),
        "converge",
        "preserve",
        true,
    ));
    assert_eq!(fs::read_dir(&dir).expect("dir").flatten().count(), 0);
    let mut real = dir.clone().into_os_string();
    real.push("/");
    assert!(super::note_at(
        super::Place::Dir(PathBuf::from(real)),
        "converge",
        "preserve",
        true,
    ));
    assert_eq!(
        fs::read(dir.join("converge-preserve")).expect("marker"),
        b"committed\n"
    );
    let _ = fs::remove_dir_all(dir);
    let _ = fs::remove_dir_all(parent);
}

fn write_mode(path: &Path, mode: u32) {
    fs::write(path, b"committed\n").expect("marker");
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode");
}

fn write_private(path: &Path) {
    fs::write(path, b"committed\n").expect("marker");
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).expect("mode");
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sim-world-native-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    fs::create_dir_all(&dir).expect("scratch");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    dir
}

fn spawn(dir: &Path, role: &str, test: &str) -> String {
    spawn_env(dir, role, test, &[])
}

fn spawn_rel(cwd: &Path, dir_env: &str, role: &str, test: &str) -> String {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .current_dir(cwd)
        .env("SIM_WORLD_NATIVE_CHILD", role)
        .env("SIM_WORLD_NATIVE_DIR", dir_env)
        .stdin(Stdio::null());
    let output = command.output().expect("later process");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "later process failed\n{stdout}\n{stderr}"
    );
    stdout
}

fn spawn_env(dir: &Path, role: &str, test: &str, extra: &[(&str, &str)]) -> String {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", role)
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(Stdio::null());
    for (key, value) in extra {
        command.env(key, value);
    }
    let output = command.output().expect("later process");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "later process failed\n{stdout}\n{stderr}"
    );
    stdout
}

fn primary_bytes(dir: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (
        fs::read(dir.join("ledger")).expect("ledger"),
        fs::read(dir.join("head")).expect("head"),
        fs::read(dir.join("seal")).expect("seal"),
    )
}

fn assert_staged_generation(
    dir: &Path,
    prior: &(Vec<u8>, Vec<u8>, Vec<u8>),
    wrote: &str,
    role: &str,
    test: &str,
) {
    assert_eq!(value(wrote, "tag"), "world/converge-v1");
    assert_ne!(value(wrote, "invokes"), "0");
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), prior.0);
    assert_eq!(fs::read(dir.join("head")).expect("head"), prior.1);
    assert_eq!(fs::read(dir.join("seal")).expect("seal"), prior.2);
    let staged = fs::read_dir(dir).expect("dir").flatten().any(|entry| {
        entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(".n."))
    });
    assert!(staged, "staged generation missing");
    let again = fact(&spawn(dir, role, test));
    assert_eq!(value(&again, "tag"), "world/converge-v1");
    assert_eq!(value(&again, "invokes"), "0");
    assert_eq!(value(&again, "effects"), "0");
}

fn assert_matching_retained(dir: &Path, case: &str, family: &str, test: &str) {
    let again = fact(&spawn(dir, case, test));
    assert_eq!(value(&again, "tag"), format!("world/{family}-v1"));
    assert_eq!(value(&again, "case"), case);
    assert_eq!(value(&again, "invokes"), "0");
    assert_eq!(value(&again, "effects"), "0");
    let native = fact(&spawn(dir, "native", test));
    assert_eq!(value(&native, "tag"), format!("world/{family}-gap-v1"));
    assert_eq!(value(&native, "reason"), "native-uncommitted");
}

fn fact(stdout: &str) -> String {
    let (_, rest) = stdout
        .split_once("NATIVE_RESULT ")
        .unwrap_or_else(|| panic!("missing native result\n{stdout}"));
    rest.lines().next().unwrap_or(rest).to_owned()
}

fn value<'a>(line: &'a str, key: &str) -> &'a str {
    line.split_whitespace()
        .find_map(|field| field.strip_prefix(&format!("{key}=")))
        .unwrap_or_else(|| panic!("missing {key} in {line}"))
}

fn print_record(record: &Datum) {
    let tag = match record {
        Datum::Node { tag, .. } => tag.as_qualified_str(),
        _ => String::new(),
    };
    println!(
        "NATIVE_RESULT tag={tag} case={} invokes={} effects={} reason={} realization={} noop={}",
        text(record, "case"),
        number(record, "invokes"),
        number(record, "effects"),
        text(record, "reason"),
        text(record, "realization"),
        bool_text(record, "noop")
    );
}

fn text(record: &Datum, name: &str) -> String {
    match field(record, name) {
        Some(Datum::String(value)) => value.clone(),
        _ => "-".to_owned(),
    }
}

fn number(record: &Datum, name: &str) -> String {
    match field(record, name) {
        Some(Datum::Number(value)) => value.canonical.clone(),
        _ => "-".to_owned(),
    }
}

fn bool_text(record: &Datum, name: &str) -> String {
    match field(record, name) {
        Some(Datum::Bool(value)) => value.to_string(),
        _ => "-".to_owned(),
    }
}

fn field<'a>(record: &'a Datum, name: &str) -> Option<&'a Datum> {
    let Datum::Node { fields, .. } = record else {
        return None;
    };
    fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
}
