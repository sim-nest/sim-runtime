// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One fresh process measures the hold, then `prove complete` reads that
//! measurement. Support 9 and support 10 both leave the returned gaps.
//! The other open-log gaps stay, so this return is not a seal.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::Command;

use sim_kernel::Datum;

struct OwnedDir(PathBuf);

impl Drop for OwnedDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct StageRoot;

impl Drop for StageRoot {
    fn drop(&mut self) {
        crate::stage_one::set_stage_observation_root(None);
    }
}

#[test]
fn a_fresh_process_closes_supports_9_and_10() {
    if std::env::var_os("SIM_WORLD_PAIR_CHILD").is_some() {
        fresh_child();
        return;
    }
    assert!(
        std::env::var_os("SIM_WORLD_NATIVE_DIR").is_none(),
        "parent switched onto the native dir"
    );
    let stage = crate::converge::native_store::private_hold_dir();
    let _stage = OwnedDir(stage.clone());
    let _root = StageRoot;
    crate::stage_one::set_stage_observation_root(Some(stage.clone()));
    let log = super::tests::open_log("pair-once");
    let occurrence = crate::succeed::occurrence_of(&log);
    crate::stage_one::execute_for(&occurrence).expect("stage owner");
    let document = super::tests::document(&log);
    let doc_path = stage.join("pair-document.txt");
    write_private(&doc_path, document.as_bytes());
    let native = crate::converge::native_store::private_hold_dir();
    let _native = OwnedDir(native.clone());
    let mut child = Command::new(std::env::current_exe().expect("test exe"));
    child.env("SIM_WORLD_PAIR_CHILD", "1");
    child.env("SIM_WORLD_PAIR_STAGE", &stage);
    child.env("SIM_WORLD_PAIR_DOC", &doc_path);
    child.env("SIM_WORLD_PAIR_OCCURRENCE", &occurrence);
    child.env("SIM_WORLD_NATIVE_DIR", &native);
    child.arg(concat!(
        "completion::native_cleanup::cleanup_retain::pair::",
        "a_fresh_process_closes_supports_9_and_10"
    ));
    child.arg("--exact");
    child.arg("--nocapture");
    let output = child.output().expect("spawn pair");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "fresh pair failed: {stdout} {stderr}"
    );
    assert!(stdout.contains("PAIR_HOLDS 1\n"), "{stdout}");
    assert!(stdout.contains("PAIR_SUPPORT_9 0\n"), "{stdout}");
    assert!(stdout.contains("PAIR_SUPPORT_10 0\n"), "{stdout}");
    assert!(stdout.contains("PAIR_DOMAIN_EMPTY 1\n"), "{stdout}");
    assert!(stdout.contains("PAIR_SEAL 0\n"), "{stdout}");
    assert!(stdout.contains("PAIR_REOPEN_HOLDS 0\n"), "{stdout}");
    assert!(
        std::env::var_os("SIM_WORLD_NATIVE_DIR").is_none(),
        "parent switched onto the native dir"
    );
}

fn fresh_child() {
    let stage = PathBuf::from(std::env::var("SIM_WORLD_PAIR_STAGE").expect("stage"));
    let _root = StageRoot;
    crate::stage_one::set_stage_observation_root(Some(stage));
    let doc_path = std::env::var("SIM_WORLD_PAIR_DOC").expect("document");
    let document = fs::read_to_string(doc_path).expect("read document");
    let occurrence = std::env::var("SIM_WORLD_PAIR_OCCURRENCE").expect("occurrence");
    let command = crate::WorldCommandLib::new().expect("command");
    let argv = [
        "sim".to_owned(),
        "measure".to_owned(),
        "hold".to_owned(),
        occurrence.clone(),
    ];
    let measured = crate::command::dispatch_argv(&command, &argv).expect("hold dispatch");
    assert_eq!(text_field(&measured, "occurrence"), occurrence);
    let reopened = super::super::reopen_recorded(&occurrence);
    let reopen_holds = reopened.is_some_and(|trace| trace.holds());
    assert!(!reopen_holds, "a reopened file counted as the measurement");
    let live = crate::completion::cleanup_for(&occurrence);
    assert!(
        live.is_some_and(|trace| trace.holds()),
        "this process did not measure the hold"
    );
    let returned = super::tests::run(&document);
    let missing = super::tests::field(&returned, "missing");
    let domain = super::tests::field(&returned, "domain");
    let support_9 = super::tests::support_9(&returned);
    let support_10 = missing.lines().any(|line| line == "claim 21 support-10");
    println!("PAIR_REOPEN_HOLDS {}", u8::from(reopen_holds));
    println!("PAIR_HOLDS 1");
    println!("PAIR_SUPPORT_9 {}", u8::from(support_9));
    println!("PAIR_SUPPORT_10 {}", u8::from(support_10));
    println!("PAIR_DOMAIN_EMPTY {}", u8::from(domain.is_empty()));
    println!("PAIR_SEAL {}", u8::from(missing.is_empty()));
    println!("PAIR_MISSING {}", missing.replace('\n', " | "));
    assert!(!support_9, "{missing}");
    assert!(!support_10, "{missing}");
    assert!(domain.is_empty(), "{domain} {missing}");
    assert!(!missing.is_empty(), "matched pair sealed the open log");
    assert!(
        missing.lines().any(|line| line == "claim 17 replay-digest"),
        "{missing}"
    );
    assert!(
        missing
            .lines()
            .any(|line| line == "claim 12 artifact-postimage"),
        "{missing}"
    );
    assert!(
        missing
            .lines()
            .any(|line| line == "claim 21 release-missing"),
        "{missing}"
    );
    assert!(
        missing
            .lines()
            .all(|line| line != "claim 8 support-missing"),
        "{missing}"
    );
}

fn write_private(path: &std::path::Path, body: &[u8]) {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .expect("document");
    file.write_all(body).expect("document bytes");
}

fn text_field(value: &Datum, name: &str) -> String {
    let Datum::Node { fields, .. } = value else {
        panic!("hold record is not a node");
    };
    for (field, inner) in fields {
        if field.as_qualified_str() == name {
            let Datum::String(text) = inner else {
                panic!("{name} is not text");
            };
            return text.clone();
        }
    }
    panic!("missing {name}");
}
