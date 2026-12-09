// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// An empty retry publishes with expected None and does not adopt a rival
// head. A payload that was read and did not match is not a missing head.

use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

use sim_lib_journal::{BackendCapabilities, HostDirJournalBackend, Journal, JournalHead};

fn child_delivery() -> bool {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            true
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            true
        }
        Some(other) => panic!("unexpected child {other}"),
        None => false,
    }
}

#[test]
fn a_rival_plain_head_survives_the_empty_retry() {
    if child_delivery() {
        return;
    }
    let name = test_name("a_rival_plain_head_survives_the_empty_retry");
    assert_rival_kept(
        &name,
        "rival-plain-head",
        "SIM_WORLD_NATIVE_PAUSE_ABSENT",
        "absent-arrived",
        "absent-release",
        true,
        false,
    );
}

#[test]
fn a_rival_before_the_empty_read_is_not_success() {
    if child_delivery() {
        return;
    }
    let name = test_name("a_rival_before_the_empty_read_is_not_success");
    assert_rival_kept(
        &name,
        "rival-before-read",
        "SIM_WORLD_NATIVE_PAUSE_EMPTY",
        "empty-arrived",
        "empty-release",
        true,
        false,
    );
}

#[test]
fn an_empty_observation_does_not_adopt_a_later_head() {
    if child_delivery() {
        return;
    }
    let name = test_name("an_empty_observation_does_not_adopt_a_later_head");
    assert_rival_kept(
        &name,
        "empty-observation",
        "SIM_WORLD_NATIVE_PAUSE_ABSENT",
        "absent-arrived",
        "absent-release",
        false,
        true,
    );
}

fn assert_rival_kept(
    name: &str,
    label: &str,
    pause: &str,
    arrived: &str,
    release: &str,
    lose_head: bool,
    drop_journal: bool,
) {
    let dir = super::super::scratch(label);
    assert_plain_delivery(&dir, name);
    let mut extra = vec![(pause, "1")];
    if lose_head {
        extra.push(("SIM_WORLD_NATIVE_LOSE_PLAIN_HEAD", "1"));
    }
    if drop_journal {
        extra.push(("SIM_WORLD_NATIVE_DROP_JOURNAL", "1"));
    }
    let mut retry = PauseChild::spawn(&dir, name, arrived, &extra);
    retry.wait_arrived();
    let rival = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&rival, "tag"),
        "world/deliver-v1",
        "{label} {rival}"
    );
    assert_eq!(
        super::super::value(&rival, "noop"),
        "false",
        "{label} {rival}"
    );
    let before = plain_head(&dir);
    fs::write(dir.join(release), b"1\n").expect("release");
    let wrote = super::super::fact(&retry.finish());
    assert_eq!(
        super::super::value(&wrote, "tag"),
        "world/deliver-gap-v1",
        "{label} {wrote}"
    );
    assert_eq!(
        super::super::value(&wrote, "reason"),
        "native-unretained",
        "{label} {wrote}"
    );
    assert_eq!(
        plain_head(&dir),
        before,
        "{label} appended over the rival head"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{label} {cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{label} {cold}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_matching_rival_cannot_replace_the_first_observation() {
    if child_delivery() {
        return;
    }
    let name = test_name("a_matching_rival_cannot_replace_the_first_observation");
    for foreign in [false, true] {
        let label = if foreign {
            "first-foreign"
        } else {
            "first-empty"
        };
        let dir = super::super::scratch(label);
        assert_plain_delivery(&dir, &name);
        let mut writer = PauseChild::spawn(
            &dir,
            &name,
            "cooperate-arrived-0",
            &[
                ("SIM_WORLD_NATIVE_COOPERATE", "1"),
                ("SIM_WORLD_NATIVE_PAUSE_FIRST_OBSERVATION", "1"),
            ],
        );
        writer.wait_arrived();
        let journal = dir.join("caller/deliver/native");
        fs::remove_dir_all(&journal).expect("withdraw the original");
        fs::create_dir(&journal).expect("empty journal");
        if foreign {
            plant_mismatch(&dir);
        }
        fs::write(dir.join("cooperate-release"), b"1\n").expect("release preparation");
        writer.wait_marker("first-observation-arrived");
        if foreign {
            fs::remove_dir_all(&journal).expect("withdraw the foreign journal");
        }
        let rival = super::super::fact(&super::super::spawn(&dir, "native", &name));
        assert_eq!(
            super::super::value(&rival, "tag"),
            "world/deliver-v1",
            "{rival}"
        );
        let committed = plain_head(&dir);
        fs::write(dir.join("first-observation-release"), b"1\n").expect("release observer");
        assert_unretained(&super::super::fact(&writer.finish()), label);
        assert_eq!(plain_head(&dir), committed, "{label}");
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
        fs::remove_dir_all(dir).expect("scratch");
    }
}

#[test]
fn a_plain_recheck_refuses_a_foreign_head_that_disappears() {
    if child_delivery() {
        return;
    }
    let name = test_name("a_plain_recheck_refuses_a_foreign_head_that_disappears");
    let dir = super::super::scratch("foreign-plain-recheck");
    assert_plain_delivery(&dir, &name);
    let mut writer = PauseChild::spawn(
        &dir,
        &name,
        "note-arrived-0",
        &[
            ("SIM_WORLD_NATIVE_PAUSE_NOTE", "1"),
            ("SIM_WORLD_NATIVE_DROP_MISMATCH", "1"),
        ],
    );
    writer.wait_arrived();
    let journal = dir.join("caller/deliver/native");
    fs::remove_dir_all(&journal).expect("withdraw the original");
    plant_mismatch(&dir);
    fs::write(dir.join("note-release-0"), b"1\n").expect("release plain recheck");
    assert_unretained(
        &super::super::fact(&writer.finish()),
        "foreign plain recheck",
    );
    assert!(dir.join("mismatch-removed").is_file());
    assert!(!journal.exists());
    assert_cold_uncommitted(&dir, &name, "foreign plain recheck");
    fs::remove_dir_all(dir).expect("scratch");
}

#[test]
fn a_observed_mismatch_is_not_a_missing_head() {
    if child_delivery() {
        return;
    }
    let name = test_name("a_observed_mismatch_is_not_a_missing_head");
    let healthy = super::super::scratch("mismatch-healthy");
    assert_plain_delivery(&healthy, &name);
    let _ = fs::remove_dir_all(healthy);
    assert_readable_mismatch(&name);
    assert_decision_removes_mismatch(&name);
    assert_owned_mismatch_stays_refused(&name);
}

fn assert_readable_mismatch(name: &str) {
    let dir = super::super::scratch("mismatch-readable");
    plant_mismatch(&dir);
    let before = plain_head(&dir);
    let wrote = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_unretained(&wrote, "mismatch-readable");
    assert!(
        dir.join("caller").join("deliver").join("native").is_dir(),
        "the readable mismatch lost its journal"
    );
    assert_eq!(
        plain_head(&dir),
        before,
        "readable mismatch replaced the head"
    );
    assert_cold_uncommitted(&dir, name, "mismatch-readable");
    let _ = fs::remove_dir_all(dir);
}

fn assert_decision_removes_mismatch(name: &str) {
    let dir = super::super::scratch("mismatch-dropped");
    let wrote = planted_at_publication(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_DROP_MISMATCH", "1"),
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
        ],
    );
    assert_unretained(&wrote, "mismatch-dropped");
    assert!(
        dir.join("mismatch-removed").is_file(),
        "the publication decision did not remove the journal"
    );
    assert!(
        !dir.join("caller").join("deliver").join("native").exists(),
        "the mismatched journal survived the decision"
    );
    assert_cold_uncommitted(&dir, name, "mismatch-dropped");
    let _ = fs::remove_dir_all(dir);
}

fn assert_owned_mismatch_stays_refused(name: &str) {
    let dir = super::super::scratch("mismatch-owned");
    let wrote = planted_at_publication(
        &dir,
        name,
        &[
            ("SIM_WORLD_NATIVE_DROP_OWNED_MISMATCH", "1"),
            ("SIM_WORLD_NATIVE_COOPERATE", "1"),
        ],
    );
    assert_unretained(&wrote, "mismatch-owned");
    let journal = dir.join("caller").join("deliver").join("native");
    if journal.is_dir() {
        assert!(
            open_journal(&journal).head().expect("head").is_none(),
            "publication continued after the owned mismatch"
        );
    }
    assert_cold_uncommitted(&dir, name, "mismatch-owned");
    let _ = fs::remove_dir_all(dir);
}

fn assert_unretained(wrote: &str, label: &str) {
    assert_eq!(
        super::super::value(wrote, "tag"),
        "world/deliver-gap-v1",
        "{label} {wrote}"
    );
    assert_eq!(
        super::super::value(wrote, "reason"),
        "native-unretained",
        "{label} {wrote}"
    );
}

fn assert_cold_uncommitted(dir: &Path, name: &str, label: &str) {
    let cold = super::super::fact(&super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{label} {cold}"
    );
    assert_ne!(super::super::value(&cold, "noop"), "true", "{label} {cold}");
}

fn planted_at_publication(dir: &Path, name: &str, extra: &[(&str, &str)]) -> String {
    let mut command = Command::new(std::env::current_exe().expect("exe"));
    command
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "native")
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in extra {
        command.env(key, value);
    }
    let mut writer = command.spawn().expect("writer");
    let arrived = dir.join("cooperate-arrived-0");
    let started = std::time::Instant::now();
    loop {
        if arrived.exists() {
            break;
        }
        if writer.try_wait().expect("poll").is_some() {
            let output = writer.wait_with_output().expect("output");
            panic!("writer exited before publication: {output:?}");
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            let _ = writer.kill();
            panic!("writer did not reach publication");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    plant_mismatch(dir);
    fs::write(dir.join("cooperate-release"), b"1\n").expect("release");
    let output = writer.wait_with_output().expect("wait");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "writer failed\n{stdout}\n{stderr}");
    stdout
}

fn plant_mismatch(root: &Path) {
    let dir = root.join("caller").join("deliver").join("native");
    fs::create_dir_all(&dir).expect("journal dir");
    let journal = open_journal(&dir);
    let lease = journal.acquire_lease().expect("lease");
    let object = sim_lib_journal::JournalObject::from_bytes(b"rival-payload");
    let entry = sim_lib_journal::JournalEntry::new(
        0,
        None,
        sim_kernel::Symbol::qualified("world", "caller"),
        vec![object.id.clone()],
    );
    journal
        .publish(&lease, None, vec![object], vec![entry])
        .expect("mismatch");
    for path in dir.ancestors().take(5) {
        if path == root {
            break;
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("mode");
    }
}

fn plain_head(root: &Path) -> JournalHead {
    let dir = root.join("caller").join("deliver").join("native");
    open_journal(&dir)
        .head()
        .expect("head read")
        .expect("journal head")
}

fn open_journal(dir: &Path) -> Journal<HostDirJournalBackend> {
    let port = sim_table_fs::UbuntuHostDirPort::open(dir.to_path_buf()).expect("port");
    let backend = HostDirJournalBackend::open(
        Arc::new(port),
        BackendCapabilities {
            linearizable_cas: true,
            durable_publish: true,
        },
        64,
    )
    .expect("backend");
    Journal::new(backend)
}

struct PauseChild {
    child: Option<Child>,
    dir: std::path::PathBuf,
    arrived: String,
}

impl PauseChild {
    fn spawn(dir: &Path, test: &str, arrived: &str, extra: &[(&str, &str)]) -> Self {
        let mut command = Command::new(std::env::current_exe().expect("exe"));
        command
            .args(["--exact", test, "--nocapture", "--test-threads=1"])
            .env("SIM_WORLD_NATIVE_CHILD", "native")
            .env("SIM_WORLD_NATIVE_DIR", dir)
            .envs(extra.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = command.spawn().expect("retry");
        Self {
            child: Some(child),
            dir: dir.to_path_buf(),
            arrived: arrived.to_owned(),
        }
    }

    fn wait_arrived(&mut self) {
        self.wait_marker(&self.arrived.clone());
    }

    fn wait_marker(&mut self, marker: &str) {
        let marker = self.dir.join(marker);
        let started = std::time::Instant::now();
        loop {
            if marker.exists() {
                return;
            }
            if self
                .child
                .as_mut()
                .expect("child")
                .try_wait()
                .expect("poll")
                .is_some()
            {
                let output = self.child.take().expect("child").wait_with_output();
                panic!("retry exited before the empty publish: {output:?}");
            }
            if started.elapsed() > std::time::Duration::from_secs(20) {
                panic!("retry did not reach the empty publish");
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn finish(&mut self) -> String {
        let output = self
            .child
            .take()
            .expect("child")
            .wait_with_output()
            .expect("wait");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "retry failed\n{stdout}\n{stderr}");
        stdout
    }
}

impl Drop for PauseChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
