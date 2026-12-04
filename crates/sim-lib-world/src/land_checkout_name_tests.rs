// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::Path;

struct Armed;

impl Drop for Armed {
    fn drop(&mut self) {
        super::super::fd::clear_interval();
    }
}

fn arm(when: super::super::fd::Interval, hook: fn(&Path)) -> Armed {
    super::super::fd::arm_interval(when, hook);
    Armed
}

fn move_aside_private(root: &Path) {
    let dir = root.join("src");
    fs::rename(dir.join("a.txt"), dir.join("other.txt")).unwrap();
    fs::write(dir.join("a.txt"), b"private-material:swap\n").unwrap();
}

fn move_aside_fifo(root: &Path) {
    let dir = root.join("src");
    fs::rename(dir.join("a.txt"), dir.join("other.txt")).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        dir.join("a.txt"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o644),
        0,
    )
    .unwrap();
}

fn move_aside_unreadable(root: &Path) {
    let dir = root.join("src");
    fs::rename(dir.join("a.txt"), dir.join("other.txt")).unwrap();
    fs::write(dir.join("a.txt"), b"secret\n").unwrap();
    fs::hard_link(dir.join("a.txt"), dir.join("extra.txt")).unwrap();
    let mut perms = fs::metadata(dir.join("a.txt")).unwrap().permissions();
    perms.set_mode(0o0);
    fs::set_permissions(dir.join("a.txt"), perms).unwrap();
}

fn arm_name_stat(_: &Path) {
    super::super::fd::arm_entry_names_failure();
}

#[test]
fn an_unreadable_dirt_hard_link_is_escape() {
    let repo = super::repo("dirt-mode");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    fs::hard_link(repo.join("src/a.txt"), repo.join("dirt.txt")).unwrap();
    let mut perms = fs::metadata(repo.join("src/a.txt")).unwrap().permissions();
    perms.set_mode(0o0);
    fs::set_permissions(repo.join("src/a.txt"), perms).unwrap();
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::metadata(repo.join("src/a.txt")).unwrap().len(), 6);
    assert_eq!(fs::metadata(repo.join("dirt.txt")).unwrap().len(), 6);
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_private_rename_of_an_already_landed_name_is_leakage() {
    let repo = super::repo("already-rename");
    super::write(&repo, "src/a.txt", b"A\nb\nC\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeApply, move_aside_private);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "private-leakage");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("src/other.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_fifo_rename_before_apply_is_bound() {
    let repo = super::repo("apply-fifo");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeApply, move_aside_fifo);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert!(
        fs::metadata(repo.join("src/a.txt"))
            .unwrap()
            .file_type()
            .is_fifo()
    );
    assert_eq!(fs::read(repo.join("src/other.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn an_unreadable_rename_before_apply_is_escape() {
    let repo = super::repo("apply-link");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(
        super::super::fd::Interval::BeforeApply,
        move_aside_unreadable,
    );
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::metadata(repo.join("src/a.txt")).unwrap().len(), 7);
    assert_eq!(fs::read(repo.join("src/other.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_private_rename_after_the_read_leaves_the_old_inode() {
    let repo = super::repo("after-rename");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::AfterRead, move_aside_private);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "private-leakage");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("src/other.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_post_write_name_stat_failure_restores_the_prior_bytes() {
    let repo = super::repo("name-stat");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::AfterStore, arm_name_stat);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "rolled-back");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_fifo_beside_the_pin_is_bound() {
    let repo = super::repo("fifo-pin");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    let src = super::super::fd::open_src(&repo).expect("src");
    let gate = super::super::fd::target_gate(&src).expect("gate");
    let held = super::super::fd::unnamed(&src, b"A\nb\nC\n").expect("held");
    move_aside_fifo(&repo);
    let refused = super::super::fd::install(&src, &held, &gate, b"A\nb\nc\n", &repo);
    assert!(matches!(refused, Err(super::super::Stop::Bound)));
    assert!(
        fs::metadata(repo.join("src/a.txt"))
            .unwrap()
            .file_type()
            .is_fifo()
    );
    assert_eq!(fs::read(repo.join("src/other.txt")).unwrap(), b"A\nb\nc\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn an_unreadable_link_beside_the_pin_is_escape() {
    let repo = super::repo("link-pin");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    let src = super::super::fd::open_src(&repo).expect("src");
    let gate = super::super::fd::target_gate(&src).expect("gate");
    let held = super::super::fd::unnamed(&src, b"A\nb\nC\n").expect("held");
    move_aside_unreadable(&repo);
    let refused = super::super::fd::install(&src, &held, &gate, b"A\nb\nc\n", &repo);
    assert!(matches!(refused, Err(super::super::Stop::Alias)));
    assert_eq!(fs::metadata(repo.join("src/a.txt")).unwrap().len(), 7);
    assert_eq!(fs::read(repo.join("src/other.txt")).unwrap(), b"A\nb\nc\n");
    let _ = fs::remove_dir_all(&repo);
}
