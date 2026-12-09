// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

#[test]
fn an_open_repair_cannot_land_inside_the_held_publish() {
    if super::child_handled() {
        return;
    }
    let name = test_name("an_open_repair_cannot_land_inside_the_held_publish");
    let dir = super::super::scratch("held-order");
    let paired = super::super::spawn_env(
        &dir,
        "held-order",
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_HELD", "1"),
        ],
    );
    assert_eq!(super::label(&paired, "HELD_WINNER "), "journal", "{paired}");
    let before: usize = super::label(&paired, "HELD_BEFORE ")
        .parse()
        .expect("before");
    let after: usize = super::label(&paired, "HELD_AFTER ").parse().expect("after");
    assert!(after > before, "{paired}");
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 1, "{paired}");
    assert_eq!(
        super::super::value(&lines[0], "reason"),
        "native-unretained",
        "{paired}"
    );
    let repair = fs::read(dir.join("repair-deliver-native")).expect("repair");
    assert!(repair.starts_with(b"open "), "{repair:?}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_locked_malformed_record_does_not_change_the_journal() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_locked_malformed_record_does_not_change_the_journal");
    let dir = super::super::scratch("malformed-locked");
    let before = super::journal_bytes(&dir);
    let paired = super::super::spawn_env(
        &dir,
        "malformed-record",
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_REPAIR_TEXT", "done 01\n"),
            ("SIM_WORLD_NATIVE_KEEP_LOCK", "1"),
        ],
    );
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 1, "{paired}");
    assert_eq!(
        super::super::value(&lines[0], "reason"),
        "native-unretained",
        "{paired}"
    );
    assert_eq!(super::journal_bytes(&dir), before, "{paired}");
    assert_eq!(
        fs::read(dir.join("repair-deliver-native")).expect("repair"),
        b"done 01\n"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_malformed_repair_record_does_not_unlock_the_append() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_malformed_repair_record_does_not_unlock_the_append");
    for body in ["done x\n", "done +01\n", "done 0\n"] {
        refuse_planted(&name, body);
    }
}

fn refuse_planted(name: &str, body: &str) {
    let dir = super::super::scratch("malformed-record");
    let before = super::journal_bytes(&dir);
    let paired = super::super::spawn_env(
        &dir,
        "malformed-record",
        name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_REPAIR_TEXT", body),
        ],
    );
    let lines = super::native_lines(&paired);
    assert_eq!(lines.len(), 1, "{paired}");
    assert_eq!(
        super::super::value(&lines[0], "reason"),
        "native-unretained",
        "{paired}"
    );
    assert_eq!(super::journal_bytes(&dir), before, "{paired}");
    assert_eq!(
        fs::read(dir.join("repair-deliver-native")).expect("repair"),
        body.as_bytes(),
        "{body}"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let _ = fs::remove_dir_all(dir);
}

pub(super) fn run_held_order() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let before = super::journal_bytes(&dir);
    let writer = thread::spawn(|| crate::deliver::catalog("native").expect("writer"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    assert!(
        !repair_body(&dir).starts_with(b"open "),
        "repair opened before the hold"
    );
    fs::remove_file(dir.join(".lock")).expect("remove lock");
    fs::write(dir.join("cooperate-release-0"), b"1\n").expect("release prepare");
    super::wait_file(&dir.join("held-arrived-0"));
    let mut repair_writer = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", &exact_test(), "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "native")
        .env("SIM_WORLD_NATIVE_DIR", &dir)
        .env("SIM_WORLD_NATIVE_MARK_ORDER", "1")
        .env_remove("SIM_WORLD_NATIVE_COOPERATE")
        .env_remove("SIM_WORLD_NATIVE_PAUSE_HELD")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("repair writer");
    super::wait_file(&dir.join("order-waiting"));
    let gap = super::journal_bytes(&dir);
    assert_eq!(gap, before, "journal changed before the publish");
    assert!(
        !repair_body(&dir).starts_with(b"open "),
        "open landed in the held interval"
    );
    assert!(repair_writer.try_wait().expect("repair poll").is_none());
    fs::write(dir.join("held-release-0"), b"1\n").expect("release publish");
    super::wait_file(&dir.join("held-arrived-1"));
    let after = super::journal_bytes(&dir);
    assert_ne!(after, before, "journal publication did not win");
    assert!(
        !repair_body(&dir).starts_with(b"open "),
        "open landed before the flock dropped"
    );
    assert!(repair_writer.try_wait().expect("repair poll").is_none());
    println!();
    println!("HELD_WINNER journal");
    println!("HELD_BEFORE {}", before.len());
    println!("HELD_AFTER {}", after.len());
    fs::write(dir.join("held-release-1"), b"1\n").expect("release flock");
    let finished = repair_writer.wait_with_output().expect("repair wait");
    assert!(
        finished.status.success(),
        "repair writer failed\n{}\n{}",
        String::from_utf8_lossy(&finished.stdout),
        String::from_utf8_lossy(&finished.stderr)
    );
    assert!(
        repair_body(&dir).starts_with(b"open "),
        "repair writer did not open after the journal won"
    );
    let record = writer.join().expect("writer join");
    super::super::print_record(&record);
}

pub(super) fn run_malformed_record() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let writer = thread::spawn(|| crate::deliver::catalog("native").expect("writer"));
    super::wait_file(&dir.join("cooperate-arrived-0"));
    assert!(
        !repair_body(&dir).starts_with(b"open "),
        "repair already open"
    );
    let text =
        std::env::var("SIM_WORLD_NATIVE_REPAIR_TEXT").unwrap_or_else(|_| "done x\n".to_owned());
    fs::write(dir.join("repair-deliver-native"), text.as_bytes()).expect("malformed");
    if std::env::var_os("SIM_WORLD_NATIVE_KEEP_LOCK").is_none() {
        fs::remove_file(dir.join(".lock")).expect("remove lock");
    }
    fs::write(dir.join("cooperate-release-0"), b"1\n").expect("release");
    let record = writer.join().expect("writer join");
    super::super::print_record(&record);
}

#[test]
fn a_failed_finish_does_not_authorize_the_append() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_failed_finish_does_not_authorize_the_append");
    let dir = super::super::scratch("failed-finish");
    let paired = super::super::spawn_env(&dir, "failed-finish", &name, &[]);
    assert_eq!(
        super::label(&paired, "FINISH_REASON "),
        "native-unretained",
        "{paired}"
    );
    assert_eq!(
        super::label(&paired, "APPEND_REASON "),
        "native-unretained",
        "{paired}"
    );
    assert_eq!(super::label(&paired, "JOURNAL_SAME "), "true", "{paired}");
    let repair = fs::read(dir.join("repair-deliver-native")).expect("repair");
    assert!(repair.starts_with(b"open "), "{repair:?}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_provisional_done_does_not_refuse_before_the_lock() {
    if super::child_handled() {
        return;
    }
    let name = test_name("a_provisional_done_does_not_refuse_before_the_lock");
    let dir = super::super::scratch("restored-open");
    let prime = run_native(&dir, &name, &[]);
    let prime_line = super::native_lines(&prime).pop().expect("prime");
    assert_eq!(
        super::super::value(&prime_line, "noop"),
        "false",
        "{prime_line}"
    );
    assert!(
        !dir.join("repair-deliver-native").exists(),
        "prime left a repair"
    );
    assert!(
        !dir.join("repair-deliver-native.hold").exists(),
        "prime left a hold"
    );
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let mut finisher = spawn_named(
        &dir,
        &name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_DONE", "1"),
            ("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1"),
        ],
    );
    wait_marker(&dir, &mut finisher, "cooperate-finish-arrived-0", "finish");
    let open_body = repair_body(&dir);
    assert!(open_body.starts_with(b"open "), "{open_body:?}");
    let id = record_id(&open_body, "open ");
    let mut writer = spawn_named(
        &dir,
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_DROP_JOURNAL", "1"),
        ],
    );
    wait_marker(&dir, &mut writer, "cooperate-arrived-0", "append");
    fs::write(dir.join("cooperate-finish-release-0"), b"1\n").expect("release finish");
    wait_marker(&dir, &mut finisher, "done-visible", "finish");
    let done_body = format!("done {id}\n").into_bytes();
    assert_eq!(
        repair_body(&dir),
        done_body,
        "provisional done changed the id"
    );
    assert!(dir.join(".lock").exists(), "named lock missing");
    fs::write(dir.join("cooperate-release-0"), b"1\n").expect("release writer");
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(1) {
        assert!(
            writer.try_wait().expect("writer poll").is_none(),
            "writer refused before the restore\n{}",
            text(&dir.join("append-out"))
        );
        assert!(
            !dir.join("locked-open-matched").exists(),
            "writer decided before the finisher released the lock"
        );
        thread::sleep(std::time::Duration::from_millis(20));
    }
    fs::write(dir.join("done-release"), b"1\n").expect("release done");
    let finish_status = finisher.wait().expect("finisher");
    assert!(
        finish_status.success(),
        "finisher panicked\n{}",
        text(&dir.join("finish-err"))
    );
    wait_marker(&dir, &mut writer, "locked-open-matched", "append");
    let append_status = writer.wait().expect("writer");
    assert!(
        append_status.success(),
        "writer panicked\n{}",
        text(&dir.join("append-err"))
    );
    let finish_line = result_of(&dir.join("finish-out"));
    let writer_line = result_of(&dir.join("append-out"));
    assert_eq!(
        super::super::value(&finish_line, "reason"),
        "native-unretained",
        "{finish_line}"
    );
    assert_eq!(
        super::super::value(&writer_line, "tag"),
        "world/deliver-v1",
        "{writer_line}"
    );
    assert_eq!(
        super::super::value(&writer_line, "noop"),
        "false",
        "{writer_line}"
    );
    assert_eq!(
        repair_body(&dir),
        done_body,
        "writer did not keep the restored id"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_held_directory_blocks_the_publication_open() {
    if std::env::var_os("SIM_WORLD_NATIVE_CHANGE").is_some() {
        let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").expect("change");
        super::super::print_record(
            &crate::deliver::command(&["native".to_owned(), change]).expect("scoped"),
        );
        return;
    }
    if super::child_handled() {
        return;
    }
    let name = test_name("a_held_directory_blocks_the_publication_open");
    let dir = super::super::scratch("held-directory");
    let prime = run_native(&dir, &name, &[]);
    let prime_line = super::native_lines(&prime).pop().expect("prime");
    assert_eq!(super::super::value(&prime_line, "noop"), "false");
    assert!(!dir.join("repair-deliver-native").exists());
    let mut writer = spawn_named(
        &dir,
        &name,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_DROP_JOURNAL", "1"),
            ("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC", "1"),
            ("SIM_WORLD_NATIVE_MARK_PUBLISH", "1"),
        ],
    );
    wait_marker(&dir, &mut writer, "cooperate-arrived-0", "append");
    assert!(repair_body(&dir).is_empty());
    let aside = dir.join(".lock-aside");
    fs::rename(dir.join(".lock"), &aside).expect("hide lock");
    let change = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let mut named = spawn_scoped(&dir, &name, change);
    wait_marker(&dir, &mut named, "held-arrived-0", "scoped");
    fs::write(dir.join("held-release-0"), b"1\n").expect("release classify");
    wait_marker(&dir, &mut named, "held-arrived-1", "scoped");
    fs::rename(&aside, dir.join(".lock")).expect("restore lock");
    fs::write(dir.join("cooperate-release-0"), b"1\n").expect("release writer");
    wait_marker(&dir, &mut writer, "publish-entered", "append");
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(1) {
        assert!(writer.try_wait().expect("poll").is_none());
        assert!(repair_body(&dir).is_empty());
        thread::sleep(std::time::Duration::from_millis(20));
    }
    fs::write(dir.join("held-release-1"), b"1\n").expect("release flock");
    named.wait().expect("named");
    let named_line = result_of(&dir.join("scoped-out"));
    assert_eq!(
        super::super::value(&named_line, "tag"),
        "world/deliver-v1",
        "{named_line}"
    );
    assert_eq!(
        super::super::value(&named_line, "noop"),
        "false",
        "{named_line}"
    );
    assert!(
        writer.wait().expect("writer").success(),
        "{}",
        text(&dir.join("append-err"))
    );
    let writer_line = result_of(&dir.join("append-out"));
    assert_eq!(
        super::super::value(&writer_line, "reason"),
        "native-unretained"
    );
    assert!(repair_body(&dir).starts_with(b"open "));
    let _ = fs::remove_dir_all(dir);
}

pub(super) fn run_failed_finish() {
    let dir = std::path::PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("dir"));
    let prime = native_child(&dir, &[]);
    let prime_line = super::native_lines(&prime.stdout)
        .pop()
        .expect("prime result");
    assert_eq!(
        super::super::value(&prime_line, "noop"),
        "false",
        "prime did not deliver: {prime_line}\n{}",
        prime.stderr
    );
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let mut finisher = spawn_native(
        &dir,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_DONE", "1"),
            ("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1"),
        ],
    );
    wait_marker(&dir, &mut finisher, "cooperate-finish-arrived-0", "finish");
    let mut appender = spawn_native(
        &dir,
        &[
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_ABSENT", "1"),
            ("SIM_WORLD_NATIVE_PAUSE_HELD", "1"),
            ("SIM_WORLD_NATIVE_FAIL_BOUND_STAT", "1"),
        ],
    );
    wait_marker(&dir, &mut appender, "cooperate-arrived-0", "append");
    let aside = dir.join(".lock-aside");
    fs::rename(dir.join(".lock"), &aside).expect("hide lock");
    fs::write(dir.join("cooperate-release-0"), b"1\n").expect("release prepare");
    wait_marker(&dir, &mut appender, "absent-arrived", "append");
    fs::rename(&aside, dir.join(".lock")).expect("restore lock");
    fs::write(dir.join("cooperate-finish-release-0"), b"1\n").expect("release finish prepare");
    wait_marker(&dir, &mut finisher, "done-visible", "finish");
    let repair = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    assert!(
        repair.starts_with(b"done "),
        "provisional done was not visible: {repair:?} names {}",
        names(&dir)
    );
    let during = super::journal_bytes(&dir);
    fs::write(dir.join("absent-release"), b"1\n").expect("release absent");
    wait_marker(&dir, &mut appender, "absent-blocking", "append");
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(1) {
        assert!(
            appender.try_wait().expect("appender poll").is_none(),
            "appender left the failed finish\n{}",
            text(&dir.join("append-err"))
        );
        assert!(
            !dir.join("held-arrived-0").exists(),
            "appender classified the provisional done"
        );
        assert_eq!(
            super::journal_bytes(&dir),
            during,
            "journal grew during the finish"
        );
        thread::sleep(std::time::Duration::from_millis(20));
    }
    fs::write(dir.join("done-release"), b"1\n").expect("release finish");
    let finish_status = finisher.wait().expect("finisher wait");
    let append_status = appender.wait().expect("appender wait");
    assert!(
        finish_status.success(),
        "finisher failed\n{}",
        text(&dir.join("finish-err"))
    );
    assert!(
        append_status.success(),
        "appender failed\n{}",
        text(&dir.join("append-err"))
    );
    let finish_out = fs::read(dir.join("finish-out")).expect("finish out");
    let append_out = fs::read(dir.join("append-out")).expect("append out");
    println!();
    println!("FINISH_REASON {}", reason_of(&finish_out));
    println!("APPEND_REASON {}", reason_of(&append_out));
    println!("JOURNAL_SAME {}", super::journal_bytes(&dir) == during);
}

struct NativeOutput {
    stdout: String,
    stderr: String,
}

fn native_child(dir: &std::path::Path, env: &[(&str, &str)]) -> NativeOutput {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", &exact_test(), "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "native")
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(Stdio::null());
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().expect("native child");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "native child failed\n{stdout}\n{stderr}"
    );
    NativeOutput { stdout, stderr }
}

fn spawn_native(dir: &std::path::Path, env: &[(&str, &str)]) -> std::process::Child {
    let role = if env
        .iter()
        .any(|(key, _)| *key == "SIM_WORLD_NATIVE_COOPERATE_FINISH")
    {
        "finish"
    } else {
        "append"
    };
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", &exact_test(), "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "native")
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            fs::File::create(dir.join(format!("{role}-out"))).expect("out"),
        ))
        .stderr(Stdio::from(
            fs::File::create(dir.join(format!("{role}-err"))).expect("err"),
        ));
    for (key, value) in env {
        command.env(key, value);
    }
    command.spawn().expect(role)
}

fn wait_marker(dir: &std::path::Path, child: &mut std::process::Child, name: &str, role: &str) {
    let started = std::time::Instant::now();
    while !dir.join(name).exists() {
        if started.elapsed() > std::time::Duration::from_secs(20)
            || child.try_wait().expect("poll").is_some()
        {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "{role} missed {name}\n{}\n{}\n{}",
                text(&dir.join(format!("{role}-out"))),
                text(&dir.join(format!("{role}-err"))),
                names(dir)
            );
        }
        thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn text(path: &std::path::Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn names(dir: &std::path::Path) -> String {
    let mut found = fs::read_dir(dir)
        .expect("names")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    found.sort();
    found.join(",")
}

fn reason_of(stdout: &[u8]) -> String {
    let text = String::from_utf8_lossy(stdout);
    let line = super::native_lines(&text).pop().unwrap_or_default();
    super::super::value(&line, "reason").to_owned()
}

fn repair_body(dir: &Path) -> Vec<u8> {
    fs::read(dir.join("repair-deliver-native")).unwrap_or_default()
}

fn exact_test() -> String {
    let mut args = std::env::args();
    while let Some(arg) = args.next() {
        if arg == "--exact" {
            return args.next().expect("exact test");
        }
    }
    panic!("missing exact test");
}

fn test_name(name: &str) -> String {
    format!("converge::native_store::tests::generation_tests::held::{name}")
}

fn record_id(body: &[u8], prefix: &str) -> u64 {
    let text = std::str::from_utf8(body).unwrap_or("");
    text.strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix('\n'))
        .and_then(|rest| rest.parse().ok())
        .expect("record id")
}

fn result_of(path: &std::path::Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    super::native_lines(&text).pop().unwrap_or_default()
}

fn run_native(dir: &std::path::Path, test: &str, env: &[(&str, &str)]) -> String {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "native")
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(Stdio::null());
    for (key, value) in env {
        command.env(key, value);
    }
    let output = command.output().expect("native child");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "native child failed\n{stdout}\n{stderr}"
    );
    stdout
}

fn spawn_named(dir: &std::path::Path, test: &str, env: &[(&str, &str)]) -> std::process::Child {
    let role = if env
        .iter()
        .any(|(key, _)| *key == "SIM_WORLD_NATIVE_COOPERATE_FINISH")
    {
        "finish"
    } else {
        "append"
    };
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "native")
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            fs::File::create(dir.join(format!("{role}-out"))).expect("out"),
        ))
        .stderr(Stdio::from(
            fs::File::create(dir.join(format!("{role}-err"))).expect("err"),
        ));
    for (key, value) in env {
        command.env(key, value);
    }
    command.spawn().expect(role)
}

fn spawn_scoped(dir: &std::path::Path, test: &str, change: &str) -> std::process::Child {
    Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "native")
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .env("SIM_WORLD_NATIVE_CHANGE", change)
        .env("SIM_WORLD_NATIVE_PAUSE_HELD", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            fs::File::create(dir.join("scoped-out")).expect("out"),
        ))
        .stderr(Stdio::from(
            fs::File::create(dir.join("scoped-err")).expect("err"),
        ))
        .spawn()
        .expect("scoped")
}
