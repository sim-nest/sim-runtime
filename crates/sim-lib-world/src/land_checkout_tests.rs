// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};
use sim_kernel::Datum;

use crate::command::WorldCommandLib;
use crate::command::dispatch_argv;

static NEXT: AtomicU64 = AtomicU64::new(1);

#[test]
fn the_checkout_keeps_a_foreign_edit_and_the_second_call_writes_nothing() {
    let repo = repo("foreign");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    write(&repo, "dirt.txt", b"keep\n");
    fs::create_dir(repo.join("generated")).unwrap();
    write(&repo, "generated/out.txt", b"gen\n");
    let head = rev_parse(&repo);
    let commits = commit_count(&repo);
    let dirt_mode = fs::metadata(repo.join("dirt.txt"))
        .unwrap()
        .permissions()
        .mode();
    let root_mode = fs::metadata(&repo).unwrap().permissions().mode();
    let first = land(&repo);
    assert_eq!(tag(&first), "world/land-checkout-v1");
    assert_eq!(text(&first, "reason"), "landed");
    assert_eq!(text(&first, "disclosure"), "public");
    assert_eq!(text(&first, "git-commit"), "absent");
    assert_eq!(text(&first, "head"), head);
    assert_eq!(number(&first, "writes"), 1);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    let file_hash = sha(&fs::read(repo.join("src/a.txt")).unwrap());
    assert_eq!(text(&first, "postimage-sha256"), file_hash);
    assert_eq!(text(&first, "observed-sha256"), file_hash);
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    assert_eq!(rev_parse(&repo), head);
    assert_eq!(commit_count(&repo), commits);
    let second = land(&repo);
    assert_eq!(text(&second, "reason"), "already-landed");
    assert_eq!(text(&second, "observed-sha256"), file_hash);
    assert_eq!(number(&second, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(rev_parse(&repo), head);
    assert_eq!(
        fs::metadata(repo.join("dirt.txt"))
            .unwrap()
            .permissions()
            .mode(),
        dirt_mode
    );
    assert_eq!(fs::metadata(&repo).unwrap().permissions().mode(), root_mode);
    retire(&repo);
}

#[test]
fn a_directory_without_write_access_refuses_before_a_mutation() {
    let repo = repo("frozen-denied");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    write(&repo, "dirt.txt", b"keep\n");
    fs::create_dir(repo.join("generated")).unwrap();
    write(&repo, "generated/out.txt", b"gen\n");
    write(&repo, "src/.land-partial", b"partial-prefix-not-plan\n");
    let writable = Writable(&repo);
    let mut perms = fs::metadata(&repo).unwrap().permissions();
    perms.set_mode(0o555);
    fs::set_permissions(&repo, perms).unwrap();
    let first = land(&repo);
    drop(writable);
    assert_eq!(text(&first, "reason"), "custody-refused");
    assert_eq!(number(&first, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"partial-prefix-not-plan\n"
    );
    retire(&repo);
}

struct Writable<'a>(&'a Path);

impl Drop for Writable<'_> {
    fn drop(&mut self) {
        if let Ok(meta) = fs::metadata(self.0) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(self.0, perms);
        }
    }
}

#[test]
fn a_custody_checkout_reports_private_bytes_without_writing() {
    let repo = repo("private");
    write(&repo, "src/a.txt", b"private-material:token\n");
    write(&repo, "dirt.txt", b"keep\n");
    fs::create_dir(repo.join("generated")).unwrap();
    write(&repo, "generated/out.txt", b"gen\n");
    let landed = land(&repo);
    assert_eq!(text(&landed, "reason"), "private-leakage");
    assert_eq!(number(&landed, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    retire(&repo);
}

#[test]
fn a_custody_checkout_leaves_bytes_that_are_not_the_foreign_edit() {
    let repo = repo("changed");
    write(&repo, "src/a.txt", b"changed\n");
    write(&repo, "dirt.txt", b"keep\n");
    fs::create_dir(repo.join("generated")).unwrap();
    write(&repo, "generated/out.txt", b"gen\n");
    let landed = land(&repo);
    assert_eq!(text(&landed, "reason"), "bound");
    assert_eq!(number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"changed\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    retire(&repo);
}

#[test]
fn a_symlink_is_not_followed_and_a_rollback_restores_the_worktree() {
    let repo = repo("guards");
    let outside = beside(&repo, "outside");
    fs::write(&outside, b"outside\n").unwrap();
    fs::remove_file(repo.join("src/a.txt")).unwrap();
    std::os::unix::fs::symlink(&outside, repo.join("src/a.txt")).unwrap();
    let escaped = land(&repo);
    assert_eq!(tag(&escaped), "world/land-checkout-gap-v1");
    assert_eq!(text(&escaped, "reason"), "symlink-escape");
    assert_eq!(number(&escaped, "writes"), 0);
    assert_eq!(fs::read(&outside).unwrap(), b"outside\n");
    fs::remove_file(repo.join("src/a.txt")).unwrap();
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    write(&repo, "interrupt", b"1\n");
    write(&repo, "src/.land-partial", b"partial\n");
    let interrupted = land(&repo);
    assert_eq!(text(&interrupted, "reason"), "interrupted");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"partial\n"
    );
    fs::remove_file(repo.join("interrupt")).unwrap();
    write(&repo, "rollback", b"1\n");
    let rolled = land(&repo);
    assert_eq!(text(&rolled, "reason"), "rolled-back");
    assert_eq!(number(&rolled, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"partial\n"
    );
    fs::remove_file(repo.join("rollback")).unwrap();
    write(&repo, "src/a.txt", b"a\nb\nc\n");
    let absent = land(&repo);
    assert_eq!(text(&absent, "reason"), "foreign-absent");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"a\nb\nc\n");
    write(&repo, "src/a.txt", b"private-material:token\n");
    let leaked = land(&repo);
    assert_eq!(text(&leaked, "reason"), "private-leakage");
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:token\n"
    );
    let linked = beside(&repo, "linked");
    std::os::unix::fs::symlink(&repo, &linked).unwrap();
    let through = land(&linked);
    assert_eq!(text(&through, "reason"), "symlink-escape");
    let slashed = format!("{}/", linked.display());
    let through_slash = dispatch(&["sim", "land", "checkout", &slashed]);
    assert_eq!(text(&through_slash, "reason"), "symlink-escape");
    let dotted = format!("{}/.", linked.display());
    let through_dot = dispatch(&["sim", "land", "checkout", &dotted]);
    assert_eq!(text(&through_dot, "reason"), "symlink-escape");
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:token\n"
    );
    let outside_partial = beside(&repo, "partial");
    fs::write(&outside_partial, b"partial-target\n").unwrap();
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    std::os::unix::fs::symlink(&outside_partial, repo.join("src/.land-partial")).unwrap();
    let partial_link = land(&repo);
    assert_eq!(text(&partial_link, "reason"), "symlink-escape");
    assert_eq!(number(&partial_link, "writes"), 0);
    assert_eq!(fs::read(&outside_partial).unwrap(), b"partial-target\n");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    std::os::unix::fs::symlink(&outside_partial, repo.join("src/.land-partial")).unwrap();
    write(&repo, "rollback", b"1\n");
    let rollback_link = land(&repo);
    assert_eq!(text(&rollback_link, "reason"), "symlink-escape");
    assert_eq!(fs::read(&outside_partial).unwrap(), b"partial-target\n");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::remove_file(repo.join("rollback")).unwrap();
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    fs::create_dir_all(repo.join("generated")).unwrap();
    write(&repo, "generated/out.txt", b"gen\n");
    write(&repo, "dirt.txt", b"keep\n");
    fs::hard_link(
        repo.join("generated/out.txt"),
        repo.join("src/.land-partial"),
    )
    .unwrap();
    let aliased = land(&repo);
    assert_eq!(text(&aliased, "reason"), "hardlink-escape");
    assert_eq!(number(&aliased, "writes"), 0);
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    fs::hard_link(repo.join("dirt.txt"), repo.join("src/.land-partial")).unwrap();
    write(&repo, "rollback", b"1\n");
    let rollback_alias = land(&repo);
    assert_eq!(text(&rollback_alias, "reason"), "hardlink-escape");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::remove_file(repo.join("rollback")).unwrap();
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    write(&repo, "src/.land-partial", b"partial-prefix-not-plan\n");
    let replaced = land(&repo);
    assert_eq!(text(&replaced, "reason"), "landed");
    assert_eq!(number(&replaced, "writes"), 1);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"partial-prefix-not-plan\n"
    );
    let replaced_again = land(&repo);
    assert_eq!(text(&replaced_again, "reason"), "already-landed");
    assert_eq!(number(&replaced_again, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"partial-prefix-not-plan\n"
    );
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    fs::rename(repo.join("src"), repo.join("inside")).unwrap();
    std::os::unix::fs::symlink("inside", repo.join("src")).unwrap();
    write(&repo, "inside/a.txt", b"A\nb\nc\n");
    let through_dir = land(&repo);
    assert_eq!(text(&through_dir, "reason"), "symlink-escape");
    assert_eq!(number(&through_dir, "writes"), 0);
    assert_eq!(fs::read(repo.join("inside/a.txt")).unwrap(), b"A\nb\nc\n");
    assert!(!repo.join("inside/.land-partial").exists());
    let model = dispatch(&["sim", "land", "foreign"]);
    assert_eq!(tag(&model), "world/land-v1");
    assert_eq!(number(&model, "effects"), 0);
    assert_eq!(number(&model, "subprocesses"), 0);
    retire(&repo);
    let _ = fs::remove_file(&outside);
    let _ = fs::remove_file(&outside_partial);
    let _ = fs::remove_file(&linked);
}

#[test]
fn a_readonly_alias_and_a_private_partial_stay_unwritten() {
    let repo = repo("alias");
    fs::create_dir_all(repo.join("generated")).unwrap();
    write(&repo, "generated/out.txt", b"gen\n");
    write(&repo, "dirt.txt", b"keep\n");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    fs::hard_link(
        repo.join("generated/out.txt"),
        repo.join("src/.land-partial"),
    )
    .unwrap();
    fs::set_permissions(
        repo.join("generated/out.txt"),
        fs::Permissions::from_mode(0o444),
    )
    .unwrap();
    let aliased = land(&repo);
    assert_eq!(text(&aliased, "reason"), "hardlink-escape");
    assert_eq!(number(&aliased, "writes"), 0);
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::set_permissions(
        repo.join("generated/out.txt"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    fs::set_permissions(repo.join("dirt.txt"), fs::Permissions::from_mode(0o444)).unwrap();
    fs::hard_link(repo.join("dirt.txt"), repo.join("src/.land-partial")).unwrap();
    write(&repo, "rollback", b"1\n");
    let rollback_alias = land(&repo);
    assert_eq!(text(&rollback_alias, "reason"), "hardlink-escape");
    assert_eq!(number(&rollback_alias, "writes"), 0);
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::remove_file(repo.join("rollback")).unwrap();
    fs::set_permissions(repo.join("dirt.txt"), fs::Permissions::from_mode(0o644)).unwrap();
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    write(&repo, "src/.land-partial", b"private-material:token\n");
    let leaked = land(&repo);
    assert_eq!(text(&leaked, "reason"), "private-leakage");
    assert_eq!(number(&leaked, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    write(&repo, "interrupt", b"1\n");
    let held = land(&repo);
    assert_eq!(text(&held, "reason"), "private-leakage");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"private-material:token\n"
    );
    fs::remove_file(repo.join("interrupt")).unwrap();
    write(&repo, "rollback", b"1\n");
    let held_back = land(&repo);
    assert_eq!(text(&held_back, "reason"), "private-leakage");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    let model = dispatch(&["sim", "land", "foreign"]);
    assert_eq!(tag(&model), "world/land-v1");
    assert_eq!(number(&model, "effects"), 0);
    assert_eq!(number(&model, "subprocesses"), 0);
    retire(&repo);
}

#[test]
fn a_private_hard_link_stays_hardlink_escape_and_another_file_still_leaks() {
    let repo = repo("private-alias");
    fs::create_dir_all(repo.join("generated")).unwrap();
    write(&repo, "generated/out.txt", b"private-material:token\n");
    write(&repo, "dirt.txt", b"keep\n");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    fs::hard_link(
        repo.join("generated/out.txt"),
        repo.join("src/.land-partial"),
    )
    .unwrap();
    fs::set_permissions(
        repo.join("generated/out.txt"),
        fs::Permissions::from_mode(0o444),
    )
    .unwrap();
    let aliased = land(&repo);
    assert_eq!(text(&aliased, "reason"), "hardlink-escape");
    assert_eq!(number(&aliased, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("generated/out.txt")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    write(&repo, "rollback", b"1\n");
    let rolled = land(&repo);
    assert_eq!(text(&rolled, "reason"), "hardlink-escape");
    assert_eq!(number(&rolled, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("generated/out.txt")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::remove_file(repo.join("rollback")).unwrap();
    fs::set_permissions(
        repo.join("generated/out.txt"),
        fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    write(&repo, "generated/out.txt", b"gen\n");
    write(&repo, "dirt.txt", b"private-material:token\n");
    fs::hard_link(
        repo.join("generated/out.txt"),
        repo.join("src/.land-partial"),
    )
    .unwrap();
    let leaked = land(&repo);
    assert_eq!(text(&leaked, "reason"), "private-leakage");
    assert_eq!(number(&leaked, "writes"), 0);
    assert_eq!(
        fs::read(repo.join("dirt.txt")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(fs::read(repo.join("generated/out.txt")).unwrap(), b"gen\n");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    retire(&repo);
}

#[test]
fn a_private_partial_is_not_truncated_and_a_replaced_name_is_not_published() {
    let repo = repo("inode");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    write(&repo, "src/.land-partial", b"private-material:token\n");
    let src = super::fd::open_src(&repo).expect("src");
    let refused = super::fd::write_partial(&src, b"A\nb\nC\n");
    assert!(matches!(refused, Err(super::Stop::Leak)));
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"private-material:token\n"
    );
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    let gate = super::fd::target_gate(&src).expect("gate");
    let written = super::fd::write_partial(&src, b"A\nb\nC\n").expect("partial");
    assert!(!repo.join("src/.land-partial").exists());
    write(&repo, "src/.land-partial", b"replaced-bytes\n");
    super::fd::publish(&src, &written, &gate, b"A\nb\nc\n", &repo).expect("publish");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"replaced-bytes\n"
    );
    assert!(!repo.join("src/.land-drop").exists());
    assert!(!repo.join("src/.land-publish").exists());
    write(&repo, "src/.land-publish", b"fake-publish\n");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    let gate = super::fd::target_gate(&src).expect("gate");
    let held = super::fd::unnamed(&src, b"A\nb\nC\n").expect("held");
    super::fd::install(&src, &held, &gate, b"A\nb\nc\n", &repo).expect("repair");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(
        fs::read(repo.join("src/.land-publish")).unwrap(),
        b"fake-publish\n"
    );
    let gate = super::fd::target_gate(&src).expect("gate");
    fs::remove_file(repo.join("src/a.txt")).unwrap();
    write(&repo, "src/a.txt", b"private-material:swap\n");
    let swapped = super::fd::unnamed(&src, b"A\nb\nC\n").expect("swap");
    let refused = super::fd::install(&src, &swapped, &gate, b"A\nb\nC\n", &repo);
    assert!(matches!(refused, Err(super::Stop::Leak)));
    assert_eq!(
        fs::read(repo.join("src/a.txt")).unwrap(),
        b"private-material:swap\n"
    );
    write(&repo, "src/.land-partial", b"safe-partial\n");
    super::fd::retain_existing(&src).expect("retain");
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"safe-partial\n"
    );
    fs::remove_file(repo.join("src/.land-partial")).unwrap();
    write(&repo, "src/.land-partial", b"private-material:after\n");
    let refused = super::fd::retain_existing(&src);
    assert!(matches!(refused, Err(super::Stop::Leak)));
    assert_eq!(
        fs::read(repo.join("src/.land-partial")).unwrap(),
        b"private-material:after\n"
    );
    assert!(!repo.join("src/.land-drop").exists());
    retire(&repo);
}

#[test]
fn a_second_link_does_not_leave_the_plan_bytes_in_place() {
    let repo = repo("twolink");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    let src = super::fd::open_src(&repo).expect("src");
    write(&repo, "src/.land-restore", b"keep-restore\n");
    write(&repo, "src/.land-drop", b"keep-drop\n");
    let held = super::fd::unnamed(&src, b"A\nb\nC\n").expect("held");
    super::fd::pin(&src, &held, ".land-publish").expect("publish");
    super::fd::pin(&src, &held, ".extra").expect("extra");
    let gate = super::fd::target_gate(&src).expect("gate");
    let restored = super::fd::install(&src, &held, &gate, b"A\nb\nc\n", &repo);
    assert!(matches!(restored, Err(super::Stop::Bound)));
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("src/.extra")).unwrap(), b"A\nb\nC\n");
    assert_eq!(
        fs::read(repo.join("src/.land-restore")).unwrap(),
        b"keep-restore\n"
    );
    assert_eq!(
        fs::read(repo.join("src/.land-drop")).unwrap(),
        b"keep-drop\n"
    );
    retire(&repo);
}

#[test]
fn a_linked_inode_is_not_published_onto_the_target() {
    let repo = repo("moved");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    let src = super::fd::open_src(&repo).expect("src");
    let held = super::fd::unnamed(&src, b"A\nb\nC\n").expect("held");
    super::fd::pin(&src, &held, ".kept").expect("kept");
    write(&repo, "src/.land-publish", b"fake-publish\n");
    let gate = super::fd::target_gate(&src).expect("gate");
    let published = super::fd::install(&src, &held, &gate, b"A\nb\nc\n", &repo);
    assert!(matches!(published, Err(super::Stop::Bound)));
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("src/.kept")).unwrap(), b"A\nb\nC\n");
    assert_eq!(
        fs::read(repo.join("src/.land-publish")).unwrap(),
        b"fake-publish\n"
    );
    retire(&repo);
}

#[test]
fn a_non_utf8_private_marker_is_not_truncated() {
    let repo = repo("marker");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    let partial = b"private-material:\xff\n";
    write(&repo, "src/.land-partial", partial);
    let leaked = land(&repo);
    assert_eq!(text(&leaked, "reason"), "private-leakage");
    assert_eq!(number(&leaked, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/.land-partial")).unwrap(), partial);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    retire(&repo);
}

#[test]
fn a_changed_file_after_publish_is_not_the_observed_read() {
    let repo = repo("observe");
    write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::fd::arm_interval(super::fd::Interval::BeforeObserve, rewrite_source);
    let record = land(&repo);
    super::fd::clear_interval();
    assert_eq!(tag(&record), "world/land-checkout-gap-v1");
    assert_eq!(text(&record, "reason"), "observed-mismatch");
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"x\n");
    retire(&repo);
}

fn rewrite_source(root: &Path) {
    fs::write(root.join("src/a.txt"), b"x\n").unwrap();
}

fn repo(name: &str) -> PathBuf {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let parent =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/lc07-{name}-{id}"));
    let _ = fs::remove_dir_all(&parent);
    let root = parent.join("checkout");
    super::provision(&root).expect("provision");
    fs::create_dir_all(root.join("src")).unwrap();
    git(&root, &["init", "-b", "main"]);
    git(&root, &["config", "user.email", "bo@idipsum.se"]);
    git(&root, &["config", "user.name", "Bo Herlin"]);
    write(&root, "src/a.txt", b"a\nb\nc\n");
    git(&root, &["add", "src/a.txt"]);
    git(&root, &["commit", "-m", "base"]);
    root
}

pub(super) fn beside(root: &Path, label: &str) -> PathBuf {
    let parent = root.parent().unwrap();
    let grand = parent.parent().unwrap();
    let mut name = parent.file_name().unwrap().to_os_string();
    name.push("-");
    name.push(label);
    grand.join(name)
}

pub(super) fn retire(root: &Path) {
    if let Some(parent) = root.parent()
        && parent
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("lc07-"))
    {
        let _ = fs::remove_dir_all(parent);
        return;
    }
    let _ = fs::remove_dir_all(root);
}

fn land(root: &Path) -> Datum {
    dispatch(&["sim", "land", "checkout", &root.display().to_string()])
}

fn dispatch(args: &[&str]) -> Datum {
    let lib = WorldCommandLib::new().unwrap();
    let argv: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    dispatch_argv(&lib, &argv).unwrap_or_else(|error| panic!("{error}"))
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("-c")
        .arg("commit.gpgsign=false")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn rev_parse(root: &Path) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn commit_count(root: &Path) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-list", "--count", "HEAD"])
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    fs::write(root.join(rel), bytes).unwrap();
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn tag(value: &Datum) -> String {
    let Datum::Node { tag, .. } = value else {
        panic!("record is not a node");
    };
    tag.as_qualified_str()
}

fn text(value: &Datum, name: &str) -> String {
    let Datum::Node { fields, .. } = value else {
        panic!("record is not a node");
    };
    let found = fields
        .iter()
        .find(|(key, _)| key == &sim_kernel::Symbol::new(name))
        .unwrap();
    let Datum::String(text) = &found.1 else {
        panic!("{name} is not text");
    };
    text.clone()
}

fn number(value: &Datum, name: &str) -> u64 {
    let Datum::Node { fields, .. } = value else {
        panic!("record is not a node");
    };
    let found = fields
        .iter()
        .find(|(key, _)| key == &sim_kernel::Symbol::new(name))
        .unwrap();
    let Datum::Number(number) = &found.1 else {
        panic!("{name} is not a count");
    };
    number.canonical.parse().expect(name)
}

#[path = "land_checkout_change_tests.rs"]
mod change;
#[path = "land_checkout_head_tests.rs"]
mod head;
#[path = "land_checkout_hold_tests.rs"]
mod hold;
#[path = "transfer_installed_tests.rs"]
mod installed_transfer;
#[path = "land_checkout_name_tests.rs"]
mod name;
#[path = "land_checkout_owner_tests.rs"]
mod owner;
#[path = "land_checkout_read_tests.rs"]
mod read;
