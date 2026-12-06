// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::fs::{self, File};
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

thread_local! {
    static HELD: RefCell<Option<File>> = const { RefCell::new(None) };
}

struct Release;

impl Drop for Release {
    fn drop(&mut self) {
        HELD.with(|slot| {
            slot.borrow_mut().take();
        });
    }
}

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
    super::retire(&repo);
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
    super::retire(&repo);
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
    super::retire(&repo);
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
    super::retire(&repo);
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
    super::retire(&repo);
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
    super::retire(&repo);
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
    super::retire(&repo);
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
    super::retire(&repo);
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
    let parent_before = names(repo.parent().unwrap());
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
    assert_eq!(names(repo.parent().unwrap()), parent_before);
    super::retire(&repo);
}

fn names(dir: &Path) -> Vec<String> {
    let mut found = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    found.sort();
    found
}

#[test]
fn a_mode_only_parent_is_not_provisioned() {
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let parent =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/lc07-modeonly-{id}"));
    let _ = fs::remove_dir_all(&parent);
    fs::create_dir_all(&parent).unwrap();
    let mut perms = fs::metadata(&parent).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&parent, perms).unwrap();
    let root = parent.join("checkout");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/a.txt"), b"A\nb\nc\n").unwrap();
    let before = names(&parent);
    let landed = super::land(&root);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(root.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(names(&parent), before);
    assert!(!before.iter().any(|name| name.contains("sim-land")));
    let _ = fs::remove_dir_all(&parent);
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
    super::retire(&repo);
}

#[test]
fn a_symlink_root_is_refused_before_any_mount() {
    let repo = super::repo("symlink-root");
    let empty = super::beside(&repo, "empty");
    fs::create_dir(&empty).unwrap();
    let link = super::beside(&repo, "link");
    std::os::unix::fs::symlink(&empty, &link).unwrap();
    let landed = super::land(&link);
    assert_eq!(super::text(&landed, "reason"), "symlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    let info = fs::read_to_string("/proc/self/mountinfo").unwrap();
    assert!(!info.contains(&empty.display().to_string()));
    super::retire(&repo);
    let _ = fs::remove_dir_all(&empty);
    let _ = fs::remove_file(&link);
}

fn stamp(path: &Path) -> (i64, i64, u32) {
    let meta = fs::metadata(path).unwrap();
    (meta.ctime(), meta.ctime_nsec(), meta.permissions().mode())
}

fn assert_untouched(path: &Path, before: (i64, i64, u32)) {
    let after = stamp(path);
    assert_eq!(after, before);
}

fn assert_unmounted(path: &Path) {
    let info = fs::read_to_string("/proc/self/mountinfo").unwrap();
    assert!(!info.contains(&path.display().to_string()));
}

fn hold_dirt(root: &Path) {
    hold_open(root, "dirt.txt");
}

fn hold_target(root: &Path) {
    hold_open(root, "src/a.txt");
}

fn hold_open(root: &Path, rel: &str) {
    let file = File::options().write(true).open(root.join(rel)).unwrap();
    HELD.with(|slot| *slot.borrow_mut() = Some(file));
}

fn plant_partial(root: &Path) {
    fs::write(root.join("src/.land-partial"), b"private-material:late\n").unwrap();
}

fn swap_root(root: &Path) {
    let moved = root.with_extension("moved");
    let empty = root.with_extension("empty");
    fs::rename(root, &moved).unwrap();
    fs::create_dir(&empty).unwrap();
    std::os::unix::fs::symlink(&empty, root).unwrap();
}

#[test]
fn a_writable_dirt_descriptor_is_refused_before_a_write() {
    let repo = super::repo("held-dirt");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let root_stamp = stamp(&repo);
    let src_stamp = stamp(&repo.join("src"));
    let file_stamp = stamp(&repo.join("src/a.txt"));
    let dirt_stamp = stamp(&repo.join("dirt.txt"));
    let _release = Release;
    let _guard = arm(super::super::fd::Interval::BeforeApply, hold_dirt);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_untouched(&repo, root_stamp);
    assert_untouched(&repo.join("src"), src_stamp);
    assert_untouched(&repo.join("src/a.txt"), file_stamp);
    assert_untouched(&repo.join("dirt.txt"), dirt_stamp);
    assert_unmounted(&repo);
    super::retire(&repo);
}

#[test]
fn a_second_target_descriptor_is_refused_before_a_write() {
    let repo = super::repo("held-target");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let root_stamp = stamp(&repo);
    let src_stamp = stamp(&repo.join("src"));
    let file_stamp = stamp(&repo.join("src/a.txt"));
    let dirt_stamp = stamp(&repo.join("dirt.txt"));
    let _release = Release;
    let _guard = arm(super::super::fd::Interval::BeforeApply, hold_target);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_untouched(&repo, root_stamp);
    assert_untouched(&repo.join("src"), src_stamp);
    assert_untouched(&repo.join("src/a.txt"), file_stamp);
    assert_untouched(&repo.join("dirt.txt"), dirt_stamp);
    assert_unmounted(&repo);
    super::retire(&repo);
}

#[test]
fn a_private_partial_after_observe_is_leakage_without_a_write() {
    let repo = super::repo("late-partial");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeApply, plant_partial);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "private-leakage");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"private-material:late\n"
    );
    super::retire(&repo);
}

#[test]
fn an_interrupt_reports_a_late_private_edit() {
    let repo = super::repo("interrupt-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "interrupt", b"1\n");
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
    super::retire(&repo);
}

#[test]
fn a_second_call_rereads_before_reporting_already_landed() {
    let repo = super::repo("stale-already");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    fs::create_dir(repo.join("generated")).unwrap();
    super::write(&repo, "generated/out.txt", b"gen\n");
    let first = super::land(&repo);
    assert_eq!(super::text(&first, "reason"), "landed");
    let _guard = arm(
        super::super::fd::Interval::BeforeApply,
        rewrite_private_in_place,
    );
    let second = super::land(&repo);
    assert_eq!(super::text(&second, "reason"), "private-leakage");
    assert_eq!(super::number(&second, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    super::retire(&repo);
}

#[test]
fn a_rename_before_the_mount_does_not_publish_the_old_inode() {
    let repo = super::repo("rename-inode");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _guard = arm(super::super::fd::Interval::BeforeRevise, move_aside_private);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "private-leakage");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    assert_eq!(fs::read(repo.join("src/other.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    super::retire(&repo);
}

#[test]
fn a_replaced_root_is_not_mounted() {
    let repo = super::repo("root-swap");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    let moved = repo.with_extension("moved");
    let empty = repo.with_extension("empty");
    let _guard = arm(super::super::fd::Interval::BeforeRevise, swap_root);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "symlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(moved.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    let info = fs::read_to_string("/proc/self/mountinfo").unwrap();
    assert!(!info.contains(&empty.display().to_string()));
    assert!(!info.contains(&moved.display().to_string()));
    super::retire(&moved);
}

#[test]
fn a_packed_branch_ref_still_lands() {
    let repo = super::repo("packed-ref");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    fs::create_dir(repo.join("generated")).unwrap();
    super::write(&repo, "generated/out.txt", b"gen\n");
    super::git(&repo, &["pack-refs", "--all"]);
    let loose = repo.join(".git/refs/heads/main");
    if loose.exists() {
        fs::remove_file(&loose).unwrap();
    }
    assert!(repo.join(".git/packed-refs").is_file());
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "landed");
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    super::retire(&repo);
}

#[test]
fn a_file_cannot_be_frozen() {
    let repo = super::repo("not-dir");
    let file = repo.join("src/a.txt");
    let failed = super::land(&file);
    assert_eq!(super::text(&failed, "reason"), "symlink-escape");
    assert_eq!(super::number(&failed, "writes"), 0);
    assert_eq!(fs::read(&file).unwrap(), b"a\nb\nc\n");
    super::retire(&repo);
}

fn share_parent(root: &Path) {
    let parent = root.parent().unwrap();
    let mut perms = fs::metadata(parent).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(parent, perms).unwrap();
}

fn hold_sibling(root: &Path) {
    hold_open(root, "src/b.txt");
}

#[test]
fn a_shared_parent_is_refused_before_a_mutation() {
    let repo = super::repo("shared-parent");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    share_parent(&repo);
    let root_stamp = stamp(&repo);
    let src_stamp = stamp(&repo.join("src"));
    let file_stamp = stamp(&repo.join("src/a.txt"));
    let dirt_stamp = stamp(&repo.join("dirt.txt"));
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_untouched(&repo, root_stamp);
    assert_untouched(&repo.join("src"), src_stamp);
    assert_untouched(&repo.join("src/a.txt"), file_stamp);
    assert_untouched(&repo.join("dirt.txt"), dirt_stamp);
    assert_unmounted(&repo);
    super::retire(&repo);
}

#[test]
fn a_shared_parent_refuses_rollback_before_an_inode_write() {
    let repo = super::repo("rollback-shared");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "rollback", b"1\n");
    share_parent(&repo);
    let root_stamp = stamp(&repo);
    let src_stamp = stamp(&repo.join("src"));
    let file_stamp = stamp(&repo.join("src/a.txt"));
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_untouched(&repo, root_stamp);
    assert_untouched(&repo.join("src"), src_stamp);
    assert_untouched(&repo.join("src/a.txt"), file_stamp);
    assert_unmounted(&repo);
    super::retire(&repo);
}

#[test]
fn a_writable_sibling_descriptor_is_refused_before_a_write() {
    let repo = super::repo("held-sibling");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "src/b.txt", b"side\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let root_stamp = stamp(&repo);
    let src_stamp = stamp(&repo.join("src"));
    let file_stamp = stamp(&repo.join("src/a.txt"));
    let side_stamp = stamp(&repo.join("src/b.txt"));
    let _release = Release;
    let _guard = arm(super::super::fd::Interval::BeforeApply, hold_sibling);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("src/b.txt")).unwrap(), b"side\n");
    assert_untouched(&repo, root_stamp);
    assert_untouched(&repo.join("src"), src_stamp);
    assert_untouched(&repo.join("src/a.txt"), file_stamp);
    assert_untouched(&repo.join("src/b.txt"), side_stamp);
    assert_unmounted(&repo);
    super::retire(&repo);
}
