// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{disclose, git, number, refuse, rev, rewrite, rows, text, with_remote};

std::thread_local! {
    static ADVANCE: std::cell::RefCell<Option<(PathBuf, String)>> =
        const { std::cell::RefCell::new(None) };
    static SHIFT: std::cell::RefCell<Option<(PathBuf, String)>> =
        const { std::cell::RefCell::new(None) };
    static UPDATE_REACHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static FREEZE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn ancestor(repo: &std::path::Path, older: &str, newer: &str) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["merge-base", "--is-ancestor", older, newer])
        .status()
        .expect("ancestor")
        .success()
}

fn advance_remote() {
    let Some((bare, oid)) = ADVANCE.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    git(&bare, &["update-ref", "refs/heads/trunk", &oid]);
}

fn note_update() {
    UPDATE_REACHED.with(|slot| slot.set(true));
}

fn oid(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "Disclosure Test")
        .env("GIT_AUTHOR_EMAIL", "disclosure@example.com")
        .env("GIT_COMMITTER_NAME", "Disclosure Test")
        .env("GIT_COMMITTER_EMAIL", "disclosure@example.com")
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("utf8")
        .trim()
        .to_owned()
}

struct ClearAdvance;

impl Drop for ClearAdvance {
    fn drop(&mut self) {
        super::super::clear_before_update();
        ADVANCE.with(|slot| *slot.borrow_mut() = None);
    }
}

#[test]
fn an_ancestor_moved_after_the_last_read_stays() {
    let _clear = ClearAdvance;
    let (fix, bare, older) = with_remote("remote-ancestor");
    let middle = rev(&fix.repo(), "HEAD^1");
    let head = rev(&fix.repo(), "HEAD");
    assert!(ancestor(&fix.repo(), &middle, &head));
    assert_ne!(older, middle);
    ADVANCE.with(|slot| *slot.borrow_mut() = Some((bare.clone(), middle.clone())));
    super::super::arm_before_update(advance_remote);
    refuse(&fix, "changed-destination");
    assert_eq!(rev(&bare, "refs/heads/trunk"), middle);
    assert!(!fix.root.join("started").exists());
    assert!(!fix.root.join("attempt").exists());
}

#[test]
fn the_admitted_old_id_updates_to_the_candidate_once() {
    let (fix, bare, older) = with_remote("remote-cas");
    let head = rev(&fix.repo(), "HEAD");
    assert!(ancestor(&fix.repo(), &older, &head));
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    let record = disclose(&fix.root);
    let fields = rows(&record, "world/promote-disclose-v1");
    assert_eq!(number(fields, "starts"), 1);
    assert_eq!(number(fields, "effects"), 1);
    assert!(!super::super::git_scan::destination_was_read());
    assert_eq!(super::super::git_scan::update_spawns(), 1);
    assert!(!fix.root.join("attempt").exists());
    assert_eq!(
        std::fs::read(fix.root.join("started")).unwrap(),
        b"started\n"
    );
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    let again = disclose(&fix.root);
    let gap = rows(&again, "world/promote-disclose-gap-v1");
    assert_eq!(text(gap, "reason"), "unchecked-disclosure");
    assert_eq!(number(gap, "starts"), 0);
    assert_eq!(number(gap, "effects"), 0);
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
}

#[test]
fn a_divergent_tip_at_the_expected_id_stays() {
    let (fix, bare, older) = with_remote("remote-divergent");
    let head = rev(&fix.repo(), "HEAD");
    let tree = oid(&bare, &["rev-parse", "refs/heads/trunk^{tree}"]);
    let side = oid(&bare, &["commit-tree", &tree]);
    git(&bare, &["update-ref", "refs/heads/trunk", &side]);
    rewrite(
        &fix.root.join("binding"),
        &format!("expect {older}"),
        &format!("expect {side}"),
    );
    assert!(!ancestor(&bare, &side, &head));
    refuse(&fix, "changed-destination");
    assert_eq!(rev(&bare, "refs/heads/trunk"), side);
    assert_ne!(rev(&bare, "refs/heads/trunk"), head);
}

struct ClearStart;

impl Drop for ClearStart {
    fn drop(&mut self) {
        super::super::clear_fail_start();
        super::super::clear_before_update();
        UPDATE_REACHED.with(|slot| slot.set(false));
    }
}

#[test]
fn a_start_failure_after_the_update_keeps_the_candidate() {
    let _clear = ClearStart;
    let (fix, bare, older) = with_remote("remote-start-fail");
    let head = rev(&fix.repo(), "HEAD");
    assert!(ancestor(&fix.repo(), &older, &head));
    super::super::arm_fail_start();
    let record = disclose(&fix.root);
    let fields = rows(&record, "world/promote-disclose-gap-v1");
    assert_eq!(text(fields, "reason"), "unchecked-disclosure");
    assert_eq!(number(fields, "effects"), 1);
    assert_eq!(number(fields, "starts"), 0);
    assert!(!super::super::git_scan::destination_was_read());
    assert_eq!(super::super::git_scan::update_spawns(), 1);
    let attempt = format!("refs/heads/trunk\n{older}\n{head}\n");
    assert_eq!(
        std::fs::read_to_string(fix.root.join("attempt")).unwrap(),
        attempt
    );
    assert!(!fix.root.join("started").exists());
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    git(&bare, &["update-ref", "refs/heads/trunk", &older]);
    super::super::arm_before_update(note_update);
    let again = disclose(&fix.root);
    let gap = rows(&again, "world/promote-disclose-gap-v1");
    assert_eq!(text(gap, "reason"), "unresolved-disclosure");
    assert!(!effects_present(gap));
    assert_eq!(number(gap, "starts"), 0);
    assert!(!UPDATE_REACHED.with(|slot| slot.get()));
    assert!(!fix.root.join("started").exists());
    assert_eq!(
        std::fs::read_to_string(fix.root.join("attempt")).unwrap(),
        attempt
    );
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    super::super::clear_before_update();
}

fn plant_other(bare: &Path, oid: &str) {
    git(bare, &["update-ref", "refs/heads/other", oid]);
}

#[test]
fn the_named_ref_moves_and_the_other_ref_stays() {
    let (fix, bare, older) = with_remote("remote-sibling-move");
    let head = rev(&fix.repo(), "HEAD");
    plant_other(&bare, &older);
    assert!(ancestor(&bare, &older, &head));
    let record = disclose(&fix.root);
    let fields = rows(&record, "world/promote-disclose-v1");
    assert_eq!(number(fields, "starts"), 1);
    assert_eq!(number(fields, "effects"), 1);
    assert_eq!(
        std::fs::read(fix.root.join("started")).unwrap(),
        b"started\n"
    );
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    assert_eq!(rev(&bare, "refs/heads/other"), older);
}

#[test]
fn a_different_ref_at_the_same_id_stays() {
    let (fix, bare, older) = with_remote("remote-sibling-stay");
    let head = rev(&fix.repo(), "HEAD");
    plant_other(&bare, &older);
    rewrite(
        &fix.root.join("binding"),
        "destination refs/heads/trunk",
        "destination refs/heads/other",
    );
    assert_eq!(
        std::fs::read_to_string(fix.root.join("observed/destination")).unwrap(),
        "refs/heads/trunk\n"
    );
    refuse(&fix, "changed-destination");
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    assert_eq!(rev(&bare, "refs/heads/other"), older);
    assert_ne!(older, head);
}

struct ClearLost;

impl Drop for ClearLost {
    fn drop(&mut self) {
        super::super::git_scan::clear_lost_reply();
        super::super::clear_before_update();
        SHIFT.with(|slot| *slot.borrow_mut() = None);
        UPDATE_REACHED.with(|slot| slot.set(false));
    }
}

fn apply_shift() {
    let Some((bare, oid)) = SHIFT.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    git(&bare, &["update-ref", "refs/heads/trunk", &oid]);
}

fn arm_shift(bare: &Path, oid: &str) {
    SHIFT.with(|slot| *slot.borrow_mut() = Some((bare.to_path_buf(), oid.to_owned())));
    super::super::git_scan::arm_after_lost(apply_shift);
}

fn effects_present(fields: &[(sim_kernel::Symbol, sim_kernel::Datum)]) -> bool {
    fields
        .iter()
        .any(|(symbol, _)| symbol.as_qualified_str() == "effects")
}

fn held_attempt(root: &Path, bare: &Path, admitted: &str, candidate: &str, tip: &str) {
    let record = disclose(root);
    let fields = rows(&record, "world/promote-disclose-gap-v1");
    assert_eq!(text(fields, "reason"), "unresolved-disclosure");
    assert!(!effects_present(fields));
    assert_eq!(number(fields, "starts"), 0);
    assert_eq!(number(fields, "subprocesses"), 0);
    assert!(super::super::git_scan::destination_was_read());
    assert_eq!(super::super::git_scan::update_spawns(), 1);
    assert!(!root.join("started").exists());
    let attempt = format!("refs/heads/trunk\n{admitted}\n{candidate}\n");
    assert_eq!(
        std::fs::read_to_string(root.join("attempt")).unwrap(),
        attempt
    );
    assert_eq!(rev(bare, "refs/heads/trunk"), tip);
    assert_eq!(rev(bare, "refs/heads/other"), admitted);
    super::super::arm_before_update(note_update);
    let again = disclose(root);
    let gap = rows(&again, "world/promote-disclose-gap-v1");
    assert_eq!(text(gap, "reason"), "unresolved-disclosure");
    assert!(!effects_present(gap));
    assert_eq!(number(gap, "starts"), 0);
    assert!(!UPDATE_REACHED.with(|slot| slot.get()));
    assert!(!root.join("started").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("attempt")).unwrap(),
        attempt
    );
    assert_eq!(rev(bare, "refs/heads/trunk"), tip);
    assert_eq!(rev(bare, "refs/heads/other"), admitted);
    super::super::clear_before_update();
}

#[test]
fn a_lost_wait_at_the_candidate_is_not_ours() {
    let _clear = ClearLost;
    let (fix, bare, older) = with_remote("remote-lost-wait");
    let head = rev(&fix.repo(), "HEAD");
    plant_other(&bare, &older);
    super::super::git_scan::arm_lose_wait();
    held_attempt(&fix.root, &bare, &older, &head, &head);
}

#[test]
fn a_lost_exit_at_the_candidate_is_not_ours() {
    let _clear = ClearLost;
    let (fix, bare, older) = with_remote("remote-lost-exit");
    let head = rev(&fix.repo(), "HEAD");
    plant_other(&bare, &older);
    super::super::git_scan::arm_lose_exit();
    held_attempt(&fix.root, &bare, &older, &head, &head);
}

#[test]
fn a_rival_moves_the_admitted_id_to_the_candidate() {
    let _clear = ClearAdvance;
    let (fix, bare, older) = with_remote("remote-rival-candidate");
    let head = rev(&fix.repo(), "HEAD");
    assert_ne!(older, head);
    ADVANCE.with(|slot| *slot.borrow_mut() = Some((bare.clone(), head.clone())));
    super::super::arm_before_update(advance_remote);
    refuse(&fix, "changed-destination");
    assert!(super::super::git_scan::destination_was_read());
    assert_eq!(super::super::git_scan::update_spawns(), 1);
    assert!(!fix.root.join("started").exists());
    assert!(!fix.root.join("attempt").exists());
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
}

#[test]
fn a_signaled_child_after_a_move_does_not_replay() {
    let _lost = ClearLost;
    let _advance = ClearAdvance;
    let (fix, bare, older) = with_remote("remote-signal");
    let head = rev(&fix.repo(), "HEAD");
    assert_ne!(older, head);
    ADVANCE.with(|slot| *slot.borrow_mut() = Some((bare.clone(), head.clone())));
    super::super::arm_before_update(advance_remote);
    super::super::git_scan::arm_signal_child();
    let record = disclose(&fix.root);
    let gap = rows(&record, "world/promote-disclose-gap-v1");
    assert_eq!(text(gap, "reason"), "unresolved-disclosure");
    assert!(!effects_present(gap));
    assert_eq!(number(gap, "starts"), 0);
    assert_eq!(number(gap, "subprocesses"), 0);
    assert!(super::super::git_scan::destination_was_read());
    assert_eq!(super::super::git_scan::update_spawns(), 1);
    let attempt = format!("refs/heads/trunk\n{older}\n{head}\n");
    assert_eq!(
        std::fs::read_to_string(fix.root.join("attempt")).unwrap(),
        attempt
    );
    assert!(!fix.root.join("started").exists());
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    git(&bare, &["update-ref", "refs/heads/trunk", &older]);
    UPDATE_REACHED.with(|slot| slot.set(false));
    super::super::arm_before_update(note_update);
    let again = disclose(&fix.root);
    let held = rows(&again, "world/promote-disclose-gap-v1");
    assert_eq!(text(held, "reason"), "unresolved-disclosure");
    assert!(!effects_present(held));
    assert_eq!(number(held, "starts"), 0);
    assert!(!UPDATE_REACHED.with(|slot| slot.get()));
    assert!(!fix.root.join("started").exists());
    assert_eq!(
        std::fs::read_to_string(fix.root.join("attempt")).unwrap(),
        attempt
    );
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
}

#[test]
fn a_blocked_spawn_leaves_both_refs() {
    let _clear = ClearLost;
    let (fix, bare, older) = with_remote("remote-block-spawn");
    let head = rev(&fix.repo(), "HEAD");
    plant_other(&bare, &older);
    super::super::git_scan::arm_block_spawn();
    refuse(&fix, "unchecked-disclosure");
    assert!(!super::super::git_scan::destination_was_read());
    assert_eq!(super::super::git_scan::update_spawns(), 0);
    assert!(!fix.root.join("attempt").exists());
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    assert_eq!(rev(&bare, "refs/heads/other"), older);
    assert_ne!(older, head);
}

fn freeze_root() {
    let root = FREEZE.with(|slot| slot.borrow().clone());
    let Some(root) = root else {
        return;
    };
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o555)).expect("freeze");
}

struct ClearFreeze;

impl Drop for ClearFreeze {
    fn drop(&mut self) {
        super::super::clear_before_update();
        if let Some(root) = FREEZE.with(|slot| slot.borrow_mut().take()) {
            let _ = std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755));
        }
    }
}

#[test]
fn an_unstored_attempt_does_not_spawn() {
    let _clear = ClearFreeze;
    let (fix, bare, older) = with_remote("remote-unstored");
    let head = rev(&fix.repo(), "HEAD");
    FREEZE.with(|slot| *slot.borrow_mut() = Some(fix.root.clone()));
    super::super::arm_before_update(freeze_root);
    refuse(&fix, "unchecked-disclosure");
    assert!(!super::super::git_scan::destination_was_read());
    assert_eq!(super::super::git_scan::update_spawns(), 0);
    assert!(!fix.root.join("attempt").exists());
    assert!(!fix.root.join("started").exists());
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    std::fs::set_permissions(&fix.root, std::fs::Permissions::from_mode(0o755)).unwrap();
    let record = disclose(&fix.root);
    let fields = rows(&record, "world/promote-disclose-v1");
    assert_eq!(number(fields, "effects"), 1);
    assert_eq!(number(fields, "starts"), 1);
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    assert!(!fix.root.join("attempt").exists());
}

#[test]
fn a_lost_wait_that_still_shows_the_admitted_id_does_not_write_again() {
    let _clear = ClearLost;
    let (fix, bare, older) = with_remote("remote-lost-still-a");
    let head = rev(&fix.repo(), "HEAD");
    plant_other(&bare, &older);
    arm_shift(&bare, &older);
    super::super::git_scan::arm_lose_wait();
    held_attempt(&fix.root, &bare, &older, &head, &older);
    assert_ne!(older, head);
}

#[test]
fn a_lost_wait_leaves_a_rival_tip() {
    let _clear = ClearLost;
    let (fix, bare, older) = with_remote("remote-lost-rival");
    let head = rev(&fix.repo(), "HEAD");
    let middle = rev(&fix.repo(), "HEAD^1");
    plant_other(&bare, &older);
    assert_ne!(middle, older);
    assert_ne!(middle, head);
    arm_shift(&bare, &middle);
    super::super::git_scan::arm_lose_wait();
    held_attempt(&fix.root, &bare, &older, &head, &middle);
}

#[test]
fn an_unreadable_destination_does_not_authorize_another_update() {
    let _clear = ClearLost;
    let (fix, bare, older) = with_remote("remote-unreadable");
    let head = rev(&fix.repo(), "HEAD");
    plant_other(&bare, &older);
    super::super::git_scan::arm_lose_wait();
    super::super::git_scan::arm_hide_destination();
    held_attempt(&fix.root, &bare, &older, &head, &head);
}

#[derive(Clone, Copy)]
enum Late {
    Grant,
    Review,
    Head,
    Base,
    Archive,
    Validation,
    Audit,
    Replace,
}

std::thread_local! {
    static LATE: std::cell::RefCell<Option<(PathBuf, Late, String)>> =
        const { std::cell::RefCell::new(None) };
}

fn apply_late() {
    let Some((root, kind, other)) = LATE.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    let observed = root.join("observed");
    match kind {
        Late::Grant => std::fs::write(observed.join("grant"), "grant-2\n").unwrap(),
        Late::Review => std::fs::write(observed.join("review"), "note\nVERDICT: REJECT\n").unwrap(),
        Late::Head => std::fs::write(observed.join("candidate"), format!("{other}\n")).unwrap(),
        Late::Base => std::fs::write(observed.join("base"), format!("{other}\n")).unwrap(),
        Late::Archive => {
            let mut bytes = std::fs::read(observed.join("package")).unwrap();
            match bytes.last_mut() {
                Some(last) => *last ^= 0x01,
                None => bytes.push(b'x'),
            }
            std::fs::write(observed.join("package"), bytes).unwrap();
        }
        Late::Validation => {
            std::fs::write(observed.join("validation"), "VALIDATE_EXIT:1\n").unwrap()
        }
        Late::Audit => std::fs::write(observed.join("audit"), "AUDIT_OTHER\n").unwrap(),
        Late::Replace => {
            let text = std::fs::read_to_string(root.join("binding")).unwrap();
            let replaced = text.replacen("grant grant-1\n", "grant grant-2\n", 1);
            assert_ne!(replaced, text);
            std::fs::write(root.join("binding"), replaced).unwrap();
            std::fs::write(observed.join("grant"), "grant-2\n").unwrap();
        }
    }
}

struct ClearLate;

impl Drop for ClearLate {
    fn drop(&mut self) {
        super::super::clear_before_update();
        LATE.with(|slot| *slot.borrow_mut() = None);
    }
}

#[test]
fn a_late_input_change_does_not_replace_the_admitted_operation() {
    let _clear = ClearLate;
    let cases = [
        ("late-grant", Late::Grant, "changed-grant"),
        ("late-review", Late::Review, "rejected-review"),
        ("late-head", Late::Head, "changed-head"),
        ("late-base", Late::Base, "changed-base"),
        ("late-archive", Late::Archive, "changed-archive"),
        ("late-validation", Late::Validation, "unchecked-validation"),
        ("late-audit", Late::Audit, "unchecked-audit"),
        ("late-replace", Late::Replace, "changed-grant"),
    ];
    for (label, kind, reason) in cases {
        let (fix, bare, older) = with_remote(label);
        let head = rev(&fix.repo(), "HEAD");
        assert_ne!(older, head);
        assert_eq!(rev(&bare, "refs/heads/trunk"), older);
        LATE.with(|slot| *slot.borrow_mut() = Some((fix.root.clone(), kind, older.clone())));
        super::super::arm_before_update(apply_late);
        refuse(&fix, reason);
        assert_eq!(rev(&bare, "refs/heads/trunk"), older);
        assert_ne!(rev(&bare, "refs/heads/trunk"), head);
        assert!(!fix.root.join("attempt").exists());
        assert!(!fix.root.join("started").exists());
        assert_eq!(super::super::git_scan::update_spawns(), 0);
        super::super::clear_before_update();
    }
}
