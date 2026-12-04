// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::process::Command;
use std::thread;

#[test]
fn a_hard_linked_target_is_escape_before_its_bytes_are_scanned() {
    let repo = super::repo("target-link");
    super::write(&repo, "src/a.txt", b"private-material:token\n");
    fs::hard_link(repo.join("src/a.txt"), repo.join("dirt.txt")).unwrap();
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(
        fs::read(repo.join("dirt.txt")).unwrap(),
        b"private-material:token\n"
    );
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_hard_linked_foreign_target_is_not_rewritten() {
    let repo = super::repo("target-foreign");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    fs::hard_link(repo.join("src/a.txt"), repo.join("src/a-link.txt")).unwrap();
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("src/a-link.txt")).unwrap(), b"A\nb\nc\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_generated_symlink_is_not_followed() {
    let repo = super::repo("genlink");
    let outside = repo.with_extension("outside");
    let _ = fs::remove_dir_all(&outside);
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("out.txt"), b"private-material:token\n").unwrap();
    std::os::unix::fs::symlink(&outside, repo.join("generated")).unwrap();
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "symlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(outside.join("out.txt")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&outside);
}

#[test]
fn a_same_inode_private_replacement_stays() {
    let repo = super::repo("same-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    let src = super::super::fd::open_src(&repo).expect("src");
    let gate = super::super::fd::target_gate(&src).expect("gate");
    let held = super::super::fd::unnamed(&src, b"A\nb\nC\n").expect("held");
    super::write(&repo, "src/a.txt", b"private-material:swap\n");
    let refused = super::super::fd::install(&src, &held, &gate, b"A\nb\nc\n");
    assert!(matches!(refused, Err(super::super::Stop::Leak)));
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_changed_target_is_left_when_publication_is_refused() {
    let repo = super::repo("changed");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    let src = super::super::fd::open_src(&repo).expect("src");
    let gate = super::super::fd::target_gate(&src).expect("gate");
    let held = super::super::fd::unnamed(&src, b"A\nb\nC\n").expect("held");
    super::write(&repo, "src/a.txt", b"changed\n");
    let refused = super::super::fd::install(&src, &held, &gate, b"A\nb\nc\n");
    assert!(matches!(refused, Err(super::super::Stop::Bound)));
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"changed\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_failed_extension_leaves_the_destination() {
    if std::env::var_os("LC07_RLIMIT_CHILD").is_some() {
        rlimit_child();
        return;
    }
    let exe = std::env::current_exe().expect("exe");
    let name = thread::current().name().expect("test name").to_owned();
    let output = Command::new("bash")
        .arg("-c")
        .arg("trap '' XFSZ; exec \"$0\" \"$1\" --exact --test-threads=1")
        .arg(&exe)
        .arg(&name)
        .env("LC07_RLIMIT_CHILD", "1")
        .output()
        .expect("child");
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "name {name}\nstatus {}\n{stdout}{stderr}",
        output.status
    );
}

fn rlimit_child() {
    let repo = super::repo("rlimit");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    let src = super::super::fd::open_src(&repo).expect("src");
    let gate = super::super::fd::target_gate(&src).expect("gate");
    let held = super::super::fd::unnamed(&src, b"plan-exceeds-limit\n").expect("held");
    let limit = rustix::process::Rlimit {
        current: Some(0),
        maximum: Some(0),
    };
    rustix::process::setrlimit(rustix::process::Resource::Fsize, limit).expect("limit");
    let refused = super::super::fd::install(&src, &held, &gate, b"A\nb\nc\n");
    assert!(
        matches!(refused, Err(super::super::Stop::Bound)),
        "{refused:?}"
    );
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    let _ = fs::remove_dir_all(&repo);
}
