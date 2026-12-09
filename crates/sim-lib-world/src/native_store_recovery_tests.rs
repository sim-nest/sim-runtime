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

#[test]
fn a_rival_plain_head_survives_the_empty_retry() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_rival_plain_head_survives_the_empty_retry");
    let dir = super::super::scratch("rival-plain-head");
    assert_plain_delivery(&dir, &name);
    let mut retry = PauseChild::spawn(&dir, &name);
    retry.wait_arrived();
    let rival = super::super::fact(&super::super::spawn(&dir, "native", &name));
    assert_eq!(
        super::super::value(&rival, "tag"),
        "world/deliver-v1",
        "{rival}"
    );
    assert_eq!(super::super::value(&rival, "noop"), "false", "{rival}");
    let before = plain_head(&dir);
    fs::write(dir.join("absent-release"), b"1\n").expect("release");
    let wrote = super::super::fact(&retry.finish());
    assert_eq!(
        super::super::value(&wrote, "tag"),
        "world/deliver-gap-v1",
        "{wrote}"
    );
    assert_eq!(
        super::super::value(&wrote, "reason"),
        "native-unretained",
        "{wrote}"
    );
    let after = plain_head(&dir);
    assert_eq!(after, before, "retry appended over the rival head");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &name));
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_observed_mismatch_is_not_a_missing_head() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = test_name("a_observed_mismatch_is_not_a_missing_head");
    let healthy = super::super::scratch("mismatch-healthy");
    assert_plain_delivery(&healthy, &name);
    let _ = fs::remove_dir_all(healthy);
    assert_mismatch_refuses(&name, false);
    assert_mismatch_refuses(&name, true);
}

fn assert_mismatch_refuses(name: &str, drop_after_read: bool) {
    let label = if drop_after_read {
        "mismatch-dropped"
    } else {
        "mismatch-readable"
    };
    let dir = super::super::scratch(label);
    plant_mismatch(&dir);
    let before = plain_head(&dir);
    let wrote = if drop_after_read {
        super::super::fact(&super::super::spawn_env(
            &dir,
            "native",
            name,
            &[("SIM_WORLD_NATIVE_DROP_MISMATCH", "1")],
        ))
    } else {
        super::super::fact(&super::super::spawn(&dir, "native", name))
    };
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
    let journal = dir.join("caller").join("deliver").join("native");
    if journal.is_dir() {
        assert_eq!(
            plain_head(&dir),
            before,
            "{label} replaced the mismatched head"
        );
    }
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{label} {cold}"
    );
    assert_ne!(super::super::value(&cold, "noop"), "true", "{label} {cold}");
    let _ = fs::remove_dir_all(dir);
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
}

impl PauseChild {
    fn spawn(dir: &Path, test: &str) -> Self {
        let child = Command::new(std::env::current_exe().expect("exe"))
            .args(["--exact", test, "--nocapture", "--test-threads=1"])
            .env("SIM_WORLD_NATIVE_CHILD", "native")
            .env("SIM_WORLD_NATIVE_DIR", dir)
            .env("SIM_WORLD_NATIVE_LOSE_PLAIN_HEAD", "1")
            .env("SIM_WORLD_NATIVE_PAUSE_ABSENT", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("retry");
        Self {
            child: Some(child),
            dir: dir.to_path_buf(),
        }
    }

    fn wait_arrived(&mut self) {
        let marker = self.dir.join("absent-arrived");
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
