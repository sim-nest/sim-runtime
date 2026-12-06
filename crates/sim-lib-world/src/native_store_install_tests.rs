// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;

#[test]
fn interrupted_publication_does_not_commit_another_law() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("umask") => {
            let _ = rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o200));
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("deliver-stop") | Some("deliver-retry") => {
            super::print_record(&crate::deliver::catalog("native").expect("deliver"));
            return;
        }
        Some("preserve") | Some("detach-head") | Some("cr") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::install::interrupted_publication_does_not_commit_another_law";
    let umask_parent = super::scratch("umask-mode");
    let umask_dir = umask_parent.join("state");
    let narrowed = super::fact(&super::spawn(&umask_dir, "umask", name));
    assert_eq!(super::value(&narrowed, "tag"), "world/converge-v1");
    assert_eq!(
        fs::metadata(&umask_dir)
            .expect("state")
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(umask_dir.join("ledger"))
            .expect("ledger")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(umask_dir.join("head"))
            .expect("head")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(umask_dir.join("seal"))
            .expect("seal")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(umask_dir.join(".lock"))
            .expect("lock")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let umask_later = super::fact(&super::spawn(&umask_dir, "native", name));
    assert_eq!(super::value(&umask_later, "invokes"), "0");

    let interrupted = super::scratch("interrupted-deliver");
    let stopped = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", "deliver-stop")
        .env("SIM_WORLD_NATIVE_DIR", &interrupted)
        .env("SIM_WORLD_NATIVE_EXIT_BEFORE_HEAD", "1")
        .output()
        .expect("stopped deliver");
    assert_eq!(stopped.status.code(), Some(91));
    let preserved = super::fact(&super::spawn(&interrupted, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let body = fs::read(interrupted.join("ledger")).unwrap_or_default();
    assert!(
        !body
            .windows(b"deliver-native".len())
            .any(|window| window == b"deliver-native")
    );
    let fixed = super::fact(&super::spawn(&interrupted, "fixed", name));
    assert_eq!(super::value(&fixed, "reason"), "native-uncommitted");
    let retried = super::fact(&super::spawn(&interrupted, "deliver-retry", name));
    assert_eq!(super::value(&retried, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&retried, "noop"), "false");
    let fixed_again = super::fact(&super::spawn(&interrupted, "fixed", name));
    assert_eq!(super::value(&fixed_again, "noop"), "true");

    let detached = super::scratch("detach-before-head");
    let detached_line = super::fact(&super::spawn_env(
        &detached,
        "detach-head",
        name,
        &[("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD", "1")],
    ));
    assert_eq!(super::value(&detached_line, "reason"), "native-unretained");
    let detached_later = super::fact(&super::spawn(&detached, "native", name));
    assert_eq!(
        super::value(&detached_later, "reason"),
        "native-uncommitted"
    );

    let cr = super::scratch("cr-ledger");
    let mut planted = b"pub ".to_vec();
    planted.extend(std::iter::repeat_n(b'a', 64));
    planted.extend(b"\r\nlock 1 1\n");
    let ledger = cr.join("ledger");
    fs::write(&ledger, &planted).expect("plant");
    fs::set_permissions(&ledger, fs::Permissions::from_mode(0o600)).expect("mode");
    let rejected = super::fact(&super::spawn(&cr, "cr", name));
    assert_eq!(super::value(&rejected, "reason"), "native-unretained");
    assert_eq!(fs::read(&ledger).expect("kept"), planted);
    assert!(!cr.join("head").exists());
    let cr_later = super::fact(&super::spawn(&cr, "native", name));
    assert_eq!(super::value(&cr_later, "reason"), "native-uncommitted");
    assert_ne!(
        fs::read(cr.join("converge-preserve")).unwrap_or_default(),
        b"committed\n"
    );
    let _ = fs::remove_dir_all(umask_parent);
    let _ = fs::remove_dir_all(interrupted);
    let _ = fs::remove_dir_all(detached);
    let _ = fs::remove_dir_all(cr);
}
