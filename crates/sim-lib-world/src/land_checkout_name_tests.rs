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
fn a_shared_checkout_does_not_run_the_after_read_rename() {
    let repo = super::repo("after-rename");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::AfterRead, move_aside_private);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "landed");
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert!(!repo.join("src/other.txt").exists());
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
    assert_eq!(super::text(&landed, "reason"), "landed");
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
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

fn rewrite_private_in_place(root: &Path) {
    fs::write(root.join("src/a.txt"), b"private-material:swap\n").unwrap();
}

fn rewrite_dirt(root: &Path) {
    fs::write(root.join("dirt.txt"), b"other\n").unwrap();
}

#[test]
fn a_private_edit_after_observe_is_leakage_without_a_write() {
    let repo = super::repo("late-marker");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(
        super::super::fd::Interval::BeforeApply,
        rewrite_private_in_place,
    );
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "private-leakage");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_dirt_edit_after_observe_does_not_publish() {
    let repo = super::repo("late-dirt");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeApply, rewrite_dirt);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"other\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_symlink_root_is_refused_before_any_mount() {
    let repo = super::repo("symlink-root");
    let empty = repo.with_extension("empty");
    fs::create_dir(&empty).unwrap();
    let link = repo.with_extension("link");
    std::os::unix::fs::symlink(&empty, &link).unwrap();
    let landed = super::land(&link);
    assert_eq!(super::text(&landed, "reason"), "symlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    let info = fs::read_to_string("/proc/self/mountinfo").unwrap();
    assert!(!info.contains(&empty.display().to_string()));
    let _ = fs::remove_dir_all(&repo);
    let _ = fs::remove_dir_all(&empty);
    let _ = fs::remove_file(&link);
}

#[test]
fn a_file_cannot_be_frozen() {
    let repo = super::repo("not-dir");
    let file = repo.join("src/a.txt");
    let failed = super::super::custody::mount(&file);
    assert!(failed.is_err());
    assert_eq!(fs::read(&file).unwrap(), b"a\nb\nc\n");
    let _ = fs::remove_dir_all(&repo);
}
