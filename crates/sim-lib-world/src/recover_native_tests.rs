// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sim_kernel::{Datum, Symbol};

use crate::command::{WorldCommandLib, dispatch_argv};

const RECOVER_TEST: &str = "recover::native_tests::a_fresh_process_reopens_the_stored_original";
const CATALOG_RECOVER_TEST: &str =
    "recover::native_tests::a_catalog_delivery_reopens_in_a_fresh_process";
const CHANGE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const UNKNOWN: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

struct ReadyReset;

impl Drop for ReadyReset {
    fn drop(&mut self) {
        super::memory::force_unready(false);
    }
}

fn rows<'a>(record: &'a Datum, tag: &str) -> &'a [(Symbol, Datum)] {
    match record {
        Datum::Node {
            tag: found, fields, ..
        } if found.as_qualified_str() == tag => fields,
        other => panic!("expected {tag}, got {other:?}"),
    }
}

fn text(fields: &[(Symbol, Datum)], name: &str) -> String {
    match fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
    {
        Some(Datum::String(value)) => value.clone(),
        other => panic!("missing {name}: {other:?}"),
    }
}

fn number(fields: &[(Symbol, Datum)], name: &str) -> u64 {
    match fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
    {
        Some(Datum::Number(value)) => value.canonical.parse().expect("count"),
        other => panic!("missing {name}: {other:?}"),
    }
}

#[test]
fn native_before_a_recovery_is_a_gap() {
    let _reset = ReadyReset;
    super::memory::force_unready(true);
    let record = super::run("native").expect("early native");
    let fields = rows(&record, "world/recover-gap-v1");
    assert_eq!(text(fields, "reason"), "native-uncommitted");
    assert_eq!(number(fields, "effects"), 0);
    let again = super::run("native").expect("early native stays uncached");
    assert_eq!(
        text(rows(&again, "world/recover-gap-v1"), "reason"),
        "native-uncommitted"
    );
    super::memory::force_unready(false);
    let first = super::run("stop").expect("stop");
    assert_eq!(text(rows(&first, "world/recover-v1"), "case"), "stop");
    assert_ne!(number(rows(&first, "world/recover-v1"), "invokes"), 0);
    let fixed = super::run("native").expect("native");
    let fixed_fields = rows(&fixed, "world/recover-v1");
    assert_eq!(text(fixed_fields, "case"), "native");
    assert_eq!(number(fixed_fields, "invokes"), 0);
    assert_eq!(number(fixed_fields, "effects"), 0);
}

#[test]
fn native_after_stop_records_zero_work() {
    let first = super::run("stop").expect("stop");
    let stopped = rows(&first, "world/recover-v1");
    assert_eq!(text(stopped, "case"), "stop");
    assert_ne!(number(stopped, "invokes"), 0);
    assert_eq!(number(stopped, "effects"), 0);
    let second = super::run("native").expect("native");
    let fixed = rows(&second, "world/recover-v1");
    assert_eq!(text(fixed, "case"), "native");
    assert_eq!(number(fixed, "invokes"), 0);
    assert_eq!(number(fixed, "effects"), 0);
    assert_eq!(number(fixed, "subprocesses"), 0);
    let again = super::run("native").expect("cached native");
    assert_eq!(again, second);
}

#[test]
fn a_fresh_process_reopens_the_stored_original() {
    match std::env::var("SIM_WORLD_RECOVER_CHILD").ok().as_deref() {
        Some("store") => {
            store_child();
            return;
        }
        Some("read") => {
            read_child();
            return;
        }
        _ => {}
    }
    let native = Remove(private_dir("lc11-recover"));
    let specimen = Remove(private_dir("lc11-recover-specimen"));
    fs::write(specimen.0.join("marker-next"), b"marker-next").expect("specimen");
    let stored = child(&native.0, "store", CHANGE, &specimen.0);
    let delivery = parse_line(&stored);
    let rendered = crate::command::render(&delivery);
    assert!(rendered.starts_with("#(world/deliver-v1 "), "{rendered}");
    assert!(
        rendered.contains("world/deliver-observation-v1"),
        "{rendered}"
    );
    assert!(
        !rendered.contains(&native.0.display().to_string()),
        "{rendered}"
    );
    let original = find_original(&native.0);
    assert_eq!(fs::read(&original).expect("original"), b"marker-next");

    let opened = parse_line(&child(&native.0, "read", CHANGE, &specimen.0));
    let fields = rows(&opened, "world/recover-v1");
    assert_eq!(text(fields, "case"), "native");
    assert_eq!(text(fields, "payload"), "marker-next");
    assert_eq!(number(fields, "effects"), 0);
    assert_eq!(number(fields, "invokes"), 0);
    assert!(!crate::command::render(&opened).contains("/home/"));

    let unknown = parse_line(&child(&native.0, "read", UNKNOWN, &specimen.0));
    assert_eq!(
        text(rows(&unknown, "world/recover-gap-v1"), "reason"),
        "native-uncommitted"
    );
    assert_eq!(number(rows(&unknown, "world/recover-gap-v1"), "effects"), 0);

    fs::remove_file(&original).expect("remove original");
    let missing = parse_line(&child(&native.0, "read", CHANGE, &specimen.0));
    let gap_fields = rows(&missing, "world/recover-gap-v1");
    assert_eq!(text(gap_fields, "reason"), "payload-absent");
    assert_eq!(number(gap_fields, "effects"), 0);
    assert_eq!(
        fs::read(specimen.0.join("marker-next")).expect("specimen"),
        b"marker-next"
    );
}

#[test]
fn a_catalog_delivery_reopens_in_a_fresh_process() {
    match std::env::var("SIM_WORLD_RECOVER_CHILD").ok().as_deref() {
        Some("catalog-store") => {
            catalog_store_child();
            return;
        }
        Some("catalog-read") => {
            catalog_read_child();
            return;
        }
        _ => {}
    }
    let native = Remove(private_dir("lc11-recover-catalog"));
    let stored = child_named(
        CATALOG_RECOVER_TEST,
        &native.0,
        "catalog-store",
        CHANGE,
        &native.0,
    );
    let delivery = parse_line(&stored);
    let rendered = crate::command::render(&delivery);
    assert!(rendered.starts_with("#(world/deliver-v1 "), "{rendered}");
    assert!(
        rows(&delivery, "world/deliver-v1")
            .iter()
            .any(|(symbol, value)| symbol.as_qualified_str() == "noop"
                && matches!(value, Datum::Bool(false))),
        "{rendered}"
    );
    let original = find_original(&native.0);
    let payload = fs::read_to_string(&original).expect("original");
    assert!(payload.contains("world/deliver-v1"), "{payload}");
    assert!(
        !payload.contains(&native.0.display().to_string()),
        "{payload}"
    );

    let opened = parse_line(&child_named(
        CATALOG_RECOVER_TEST,
        &native.0,
        "catalog-read",
        CHANGE,
        &native.0,
    ));
    let fields = rows(&opened, "world/recover-v1");
    assert_eq!(text(fields, "case"), "native");
    assert_eq!(text(fields, "detail"), "fixed");
    assert!(
        text(fields, "payload").contains("world/deliver-v1"),
        "{opened:?}"
    );
    assert_eq!(number(fields, "effects"), 0);
    assert_eq!(number(fields, "invokes"), 0);
}

fn catalog_store_child() {
    let change = std::env::var("SIM_WORLD_RECOVER_CHANGE").expect("change");
    let record = dispatch(&["sim", "deliver", "native", &change]);
    println!("RECOVER_RECORD {}", crate::command::render(&record));
}

fn catalog_read_child() {
    let change = std::env::var("SIM_WORLD_RECOVER_CHANGE").expect("change");
    let record = dispatch(&["sim", "recover", "native", &change]);
    println!("RECOVER_RECORD {}", crate::command::render(&record));
}

fn store_child() {
    let root = std::env::var("SIM_WORLD_RECOVER_ROOT").expect("root");
    let change = std::env::var("SIM_WORLD_RECOVER_CHANGE").expect("change");
    let record = dispatch(&[
        "sim",
        "deliver",
        "native",
        &root,
        "ci/sim-kernel",
        "green",
        "provider/marker",
        "marker-next",
        &change,
    ]);
    println!("RECOVER_RECORD {}", crate::command::render(&record));
}

fn read_child() {
    let change = std::env::var("SIM_WORLD_RECOVER_CHANGE").expect("change");
    let record = dispatch(&["sim", "recover", "native", &change]);
    println!("RECOVER_RECORD {}", crate::command::render(&record));
}

fn child(native: &Path, mode: &str, change: &str, root: &Path) -> String {
    child_named(RECOVER_TEST, native, mode, change, root)
}

fn child_named(test: &str, native: &Path, mode: &str, change: &str, root: &Path) -> String {
    let output = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_RECOVER_CHILD", mode)
        .env("SIM_WORLD_NATIVE_DIR", native)
        .env("SIM_WORLD_RECOVER_CHANGE", change)
        .env("SIM_WORLD_RECOVER_ROOT", root)
        .stdin(Stdio::null())
        .output()
        .expect("fresh process");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "fresh recovery process failed\n{stdout}\n{stderr}"
    );
    stdout
}

fn parse_line(stdout: &str) -> Datum {
    let (_, rest) = stdout
        .split_once("RECOVER_RECORD ")
        .unwrap_or_else(|| panic!("missing record\n{stdout}"));
    let line = rest.lines().next().unwrap_or(rest).trim();
    crate::deliver::parse_datum(line).unwrap_or_else(|| panic!("unreadable {line}"))
}

fn dispatch(args: &[&str]) -> Datum {
    let lib = WorldCommandLib::new().expect("world command");
    let argv = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    dispatch_argv(&lib, &argv).unwrap_or_else(|error| panic!("{error}\n{args:?}"))
}

fn private_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
    fs::create_dir_all(&base).expect("target");
    let dir = fs::canonicalize(&base)
        .expect("canonical target")
        .join(format!("{label}-{nanos}"));
    fs::create_dir(&dir).expect("dir");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    dir
}

fn find_original(root: &Path) -> PathBuf {
    let mut found = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap_or_else(|error| panic!("{dir:?} {error}")) {
            let path = entry.expect("entry").path();
            let meta = fs::symlink_metadata(&path).expect("meta");
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
            } else if path.file_name().and_then(|name| name.to_str()) == Some("original") {
                found.push(path);
            }
        }
    }
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

struct Remove(PathBuf);

impl Drop for Remove {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
