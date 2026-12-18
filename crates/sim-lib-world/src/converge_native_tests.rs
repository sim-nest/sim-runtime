// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sim_kernel::{Datum, Symbol};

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

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sim-world-converge-{name}-{}-{}",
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
    let name = format!("converge::native_tests::{test}");
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", &name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", role)
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(Stdio::null());
    let output = command.output().expect("child");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "child failed\n{stdout}\n{stderr}");
    stdout
}

fn show(label: &str, record: &Datum) {
    match record {
        Datum::Node { tag, fields, .. } if tag.as_qualified_str() == "world/converge-v1" => {
            println!(
                "NATIVE_CASE {label} tag=world/converge-v1 case={} invokes={} effects={}",
                text(fields, "case"),
                number(fields, "invokes"),
                number(fields, "effects")
            );
        }
        Datum::Node { tag, fields, .. } if tag.as_qualified_str() == "world/converge-gap-v1" => {
            println!(
                "NATIVE_CASE {label} tag=world/converge-gap-v1 reason={}",
                text(fields, "reason")
            );
        }
        other => panic!("unexpected {label} record {other:?}"),
    }
}

#[test]
fn native_before_a_revision_is_a_gap() {
    let record = super::run("native").expect("early native");
    let fields = rows(&record, "world/converge-gap-v1");
    assert_eq!(text(fields, "reason"), "native-uncommitted");
    assert_eq!(number(fields, "effects"), 0);
    assert_eq!(number(fields, "subprocesses"), 0);
    let again = super::run("native").expect("early native stays uncached");
    assert_eq!(
        text(rows(&again, "world/converge-gap-v1"), "reason"),
        "native-uncommitted"
    );
}

#[test]
fn native_after_preserve_records_zero_work() {
    if std::env::var_os("SIM_WORLD_NATIVE_CHILD").is_some() {
        let root = PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("journal"));
        let first = super::run("preserve").expect("preserve");
        let preserved = rows(&first, "world/converge-v1");
        assert_eq!(text(preserved, "case"), "preserve");
        assert_ne!(number(preserved, "invokes"), 0);
        assert_eq!(number(preserved, "effects"), 0);
        let second = super::run("native").expect("native");
        let fixed = rows(&second, "world/converge-v1");
        assert_eq!(text(fixed, "case"), "native");
        assert_eq!(number(fixed, "invokes"), 0);
        assert_eq!(number(fixed, "effects"), 0);
        assert_eq!(number(fixed, "subprocesses"), 0);
        let again = super::run("native").expect("cached native");
        assert_eq!(again, second);
        assert!(
            root.join("caller")
                .join("converge")
                .join("preserve")
                .is_dir()
        );
        assert!(!root.join("caller").join("converge").join("native").exists());
        show("owned", &second);
        return;
    }
    let dir = scratch("owned");
    let out = spawn(&dir, "owned", "native_after_preserve_records_zero_work");
    assert!(
        out.contains("NATIVE_CASE owned tag=world/converge-v1 case=native invokes=0 effects=0"),
        "{out}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn native_after_a_dropped_journal_is_a_gap() {
    if std::env::var_os("SIM_WORLD_NATIVE_CHILD").is_some() {
        let root = PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("journal"));
        let first = super::run("preserve").expect("preserve");
        assert_eq!(text(rows(&first, "world/converge-v1"), "case"), "preserve");
        let second = super::run("native").expect("native");
        assert_eq!(text(rows(&second, "world/converge-v1"), "case"), "native");
        assert_eq!(number(rows(&second, "world/converge-v1"), "invokes"), 0);
        fs::remove_dir_all(&root).expect("drop journal");
        let dropped = super::run("native").expect("native after the drop");
        let fields = rows(&dropped, "world/converge-gap-v1");
        assert_eq!(text(fields, "reason"), "native-uncommitted");
        assert_eq!(number(fields, "effects"), 0);
        show("dropped", &dropped);
        return;
    }
    let dir = scratch("dropped");
    let out = spawn(&dir, "dropped", "native_after_a_dropped_journal_is_a_gap");
    assert!(
        out.contains("NATIVE_CASE dropped tag=world/converge-gap-v1 reason=native-uncommitted"),
        "{out}"
    );
    let _ = fs::remove_dir_all(dir);
}

fn arg(value: &str) -> String {
    value.to_owned()
}

const CHANGE_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CHANGE_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

#[test]
fn named_preserve_is_the_native_original() {
    if std::env::var_os("SIM_WORLD_NATIVE_CHILD").is_some() {
        let root = PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("journal"));
        let first = super::command(&[arg("preserve"), arg(CHANGE_A)]).expect("preserve");
        let preserved = rows(&first, "world/converge-v1");
        assert_eq!(text(preserved, "case"), "preserve");
        assert_ne!(number(preserved, "invokes"), 0);
        assert_eq!(number(preserved, "effects"), 0);
        let second = super::command(&[arg("native"), arg(CHANGE_A)]).expect("native");
        let fixed = rows(&second, "world/converge-v1");
        assert_eq!(text(fixed, "case"), "native");
        assert_eq!(text(fixed, "change"), CHANGE_A);
        assert_eq!(number(fixed, "invokes"), 0);
        assert_eq!(number(fixed, "effects"), 0);
        assert_eq!(number(fixed, "subprocesses"), 0);
        assert_eq!(text(preserved, "change"), CHANGE_A);
        let again = super::command(&[arg("native"), arg(CHANGE_A)]).expect("same native");
        assert_eq!(again, second);
        let other = super::command(&[arg("native"), arg(CHANGE_B)]).expect("other change");
        assert_eq!(
            text(rows(&other, "world/converge-gap-v1"), "reason"),
            "native-uncommitted"
        );
        assert!(
            root.join("caller")
                .join("converge")
                .join("preserve")
                .join(CHANGE_A)
                .is_dir()
        );
        assert!(!root.join("caller").join("converge").join("native").exists());
        show("named", &second);
        show("other", &other);
        return;
    }
    let dir = scratch("named");
    let out = spawn(&dir, "named", "named_preserve_is_the_native_original");
    assert!(
        out.contains("NATIVE_CASE named tag=world/converge-v1 case=native invokes=0 effects=0"),
        "{out}"
    );
    assert!(
        out.contains("NATIVE_CASE other tag=world/converge-gap-v1 reason=native-uncommitted"),
        "{out}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn unnamed_preserve_does_not_satisfy_a_named_native_read() {
    if std::env::var_os("SIM_WORLD_NATIVE_CHILD").is_some() {
        let first = super::command(&[arg("preserve")]).expect("unnamed preserve");
        assert_eq!(text(rows(&first, "world/converge-v1"), "case"), "preserve");
        assert_ne!(number(rows(&first, "world/converge-v1"), "invokes"), 0);
        let named = super::command(&[arg("native"), arg(CHANGE_A)]).expect("named native");
        assert_eq!(
            text(rows(&named, "world/converge-gap-v1"), "reason"),
            "native-uncommitted"
        );
        let unnamed = super::command(&[arg("native")]).expect("unnamed native");
        let fixed = rows(&unnamed, "world/converge-v1");
        assert_eq!(text(fixed, "case"), "native");
        assert_eq!(number(fixed, "invokes"), 0);
        assert_eq!(number(fixed, "effects"), 0);
        show("unnamed-refused", &named);
        show("unnamed-owned", &unnamed);
        return;
    }
    let dir = scratch("unnamed");
    let out = spawn(
        &dir,
        "unnamed",
        "unnamed_preserve_does_not_satisfy_a_named_native_read",
    );
    assert!(
        out.contains(
            "NATIVE_CASE unnamed-refused tag=world/converge-gap-v1 reason=native-uncommitted"
        ),
        "{out}"
    );
    assert!(
        out.contains(
            "NATIVE_CASE unnamed-owned tag=world/converge-v1 case=native invokes=0 effects=0"
        ),
        "{out}"
    );
    let _ = fs::remove_dir_all(dir);
}
