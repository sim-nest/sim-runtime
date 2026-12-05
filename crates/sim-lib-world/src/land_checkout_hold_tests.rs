// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::thread;

thread_local! {
    static HELD_EDIT: RefCell<Option<fs::File>> = const { RefCell::new(None) };
}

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
    let refused = super::super::fd::install(&src, &held, &gate, b"A\nb\nc\n", &repo);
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
    let refused = super::super::fd::install(&src, &held, &gate, b"A\nb\nc\n", &repo);
    assert!(matches!(refused, Err(super::super::Stop::Bound)));
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"changed\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_partial_write_restores_the_prior_bytes() {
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
    let original = b"A\nb\nc\n";
    let plan = b"plan-exceeds-limit\n";
    assert!(plan.len() > original.len());
    assert_ne!(&plan[..original.len()], &original[..]);
    let cap = u64::try_from(original.len()).expect("limit");
    let limit = rustix::process::Rlimit {
        current: Some(cap),
        maximum: Some(cap),
    };
    rustix::process::setrlimit(rustix::process::Resource::Fsize, limit).expect("limit");
    let refused = super::super::fd::install(&src, &held, &gate, original, &repo);
    assert!(
        matches!(refused, Err(super::super::Stop::Bound)),
        "{refused:?}"
    );
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    let _ = fs::remove_dir_all(&repo);
}

struct Armed;

impl Drop for Armed {
    fn drop(&mut self) {
        super::super::fd::clear_interval();
        HELD_EDIT.with(|slot| {
            slot.borrow_mut().take();
        });
    }
}

fn arm(when: super::super::fd::Interval, hook: fn(&Path)) -> Armed {
    super::super::fd::arm_interval(when, hook);
    Armed
}

fn link_dirt(root: &Path) {
    let target = root.join("src/a.txt");
    let dirt = root.join("dirt.txt");
    fs::remove_file(&dirt).unwrap();
    fs::hard_link(target, dirt).unwrap();
}

fn write_private(root: &Path) {
    fs::write(root.join("src/a.txt"), b"private-material:swap\n").unwrap();
}

fn link_side(root: &Path) {
    fs::hard_link(root.join("src/a.txt"), root.join("src/a-link.txt")).unwrap();
}

fn hold_private(root: &Path) {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join("src/a.txt"))
        .unwrap();
    file.seek(SeekFrom::Start(0)).unwrap();
    file.write_all(b"private-material:swap\n").unwrap();
    HELD_EDIT.with(|slot| {
        *slot.borrow_mut() = Some(file);
    });
}

#[test]
fn a_link_added_after_observation_is_escape() {
    let repo = super::repo("late-link");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeClass, link_dirt);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"A\nb\nc\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_private_edit_before_the_store_is_not_published() {
    let repo = super::repo("late-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeStore, write_private);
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
fn a_link_added_after_the_write_is_restored_and_escape() {
    let repo = super::repo("after-link");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::AfterStore, link_side);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("src/a-link.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_link_on_an_already_landed_target_is_escape() {
    let repo = super::repo("already-link");
    super::write(&repo, "src/a.txt", b"A\nb\nC\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeApply, link_dirt);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"A\nb\nC\n");
    let _ = fs::remove_dir_all(&repo);
}

fn keep_bytes(_: &Path) {}

#[test]
fn a_post_write_stat_failure_returns_the_restore() {
    let repo = super::repo("stat-fail");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    super::super::fd::arm_fstat_failure();
    let _guard = arm(super::super::fd::Interval::AfterStore, keep_bytes);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "rolled-back");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_descriptor_edit_after_the_read_is_not_published() {
    let repo = super::repo("held-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::AfterRead, hold_private);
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

fn replace_sole_name(root: &Path) {
    let target = root.join("src/a.txt");
    fs::remove_file(&target).unwrap();
    fs::write(&target, b"private-material:swap\n").unwrap();
}

fn replace_sole_name_public(root: &Path) {
    let target = root.join("src/a.txt");
    fs::remove_file(&target).unwrap();
    fs::write(&target, b"changed\n").unwrap();
}

fn move_aside_private(root: &Path) {
    let dir = root.join("src");
    fs::rename(dir.join("a.txt"), dir.join("other.txt")).unwrap();
    fs::write(dir.join("a.txt"), b"private-material:swap\n").unwrap();
}

fn move_aside_public(root: &Path) {
    let dir = root.join("src");
    fs::rename(dir.join("a.txt"), dir.join("other.txt")).unwrap();
    fs::write(dir.join("a.txt"), b"changed\n").unwrap();
}

fn replace_with_unreadable_link(root: &Path) {
    let dir = root.join("src");
    fs::remove_file(dir.join("a.txt")).unwrap();
    fs::write(dir.join("a.txt"), b"secret\n").unwrap();
    fs::hard_link(dir.join("a.txt"), dir.join("extra.txt")).unwrap();
    let mut perms = fs::metadata(dir.join("a.txt")).unwrap().permissions();
    perms.set_mode(0o0);
    fs::set_permissions(dir.join("a.txt"), perms).unwrap();
}

fn replace_with_fifo(root: &Path) {
    let dir = root.join("src");
    fs::remove_file(dir.join("a.txt")).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        dir.join("a.txt"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o644),
        0,
    )
    .unwrap();
}

#[test]
fn a_private_replacement_of_the_sole_name_is_leakage() {
    let repo = super::repo("sole-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeApply, replace_sole_name);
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
fn a_public_replacement_of_the_sole_name_stays_bound() {
    let repo = super::repo("sole-public");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(
        super::super::fd::Interval::BeforeApply,
        replace_sole_name_public,
    );
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"changed\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_missing_holder_listing_does_not_publish() {
    let repo = super::repo("holder-missing");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    super::super::fd::arm_holder_dir_failure();
    let _guard = arm(super::super::fd::Interval::AfterRead, hold_private);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_private_replacement_before_the_store_is_leakage() {
    let repo = super::repo("store-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeStore, replace_sole_name);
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
fn a_public_replacement_before_the_store_stays_bound() {
    let repo = super::repo("store-public");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(
        super::super::fd::Interval::BeforeStore,
        replace_sole_name_public,
    );
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"changed\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_private_replacement_after_the_store_is_leakage() {
    let repo = super::repo("after-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::AfterStore, replace_sole_name);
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
fn a_public_replacement_after_the_store_stays_bound() {
    let repo = super::repo("after-public");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(
        super::super::fd::Interval::AfterStore,
        replace_sole_name_public,
    );
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"changed\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_private_rename_before_the_store_is_leakage() {
    let repo = super::repo("rename-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeStore, move_aside_private);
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
fn a_public_rename_before_the_store_stays_bound() {
    let repo = super::repo("rename-public");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeStore, move_aside_public);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"changed\n");
    assert_eq!(fs::read(repo.join("src/other.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn an_unreadable_hard_link_is_escape_without_a_byte_scan() {
    let repo = super::repo("unreadable-link");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(
        super::super::fd::Interval::BeforeStore,
        replace_with_unreadable_link,
    );
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::metadata(repo.join("src/a.txt")).unwrap().len(), 7);
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_fifo_replacement_returns_bound_without_blocking() {
    let repo = super::repo("fifo-name");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeStore, replace_with_fifo);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert!(
        fs::metadata(repo.join("src/a.txt"))
            .unwrap()
            .file_type()
            .is_fifo()
    );
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn a_failed_holder_identity_does_not_publish() {
    let repo = super::repo("holder-stat");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    super::super::fd::arm_holder_stat_failure();
    let _guard = arm(super::super::fd::Interval::AfterRead, hold_private);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn an_unreadable_holder_entry_does_not_publish() {
    let repo = super::repo("holder-entry");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    super::super::fd::arm_holder_entry_failure();
    let _guard = arm(super::super::fd::Interval::AfterRead, hold_private);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}

#[test]
fn an_unreadable_fdinfo_does_not_publish() {
    let repo = super::repo("fdinfo-missing");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    super::super::fd::arm_fdinfo_failure();
    let _guard = arm(super::super::fd::Interval::AfterRead, hold_private);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&repo);
}
