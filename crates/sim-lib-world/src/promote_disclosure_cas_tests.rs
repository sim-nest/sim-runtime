// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{disclose, git, number, refuse, rev, rewrite, rows, text, with_remote};

std::thread_local! {
    static ADVANCE: std::cell::RefCell<Option<(PathBuf, String)>> =
        const { std::cell::RefCell::new(None) };
    static UPDATE_REACHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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
    assert!(!fix.root.join("started").exists());
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    super::super::arm_before_update(note_update);
    let again = disclose(&fix.root);
    let gap = rows(&again, "world/promote-disclose-gap-v1");
    assert_eq!(text(gap, "reason"), "changed-destination");
    assert_eq!(number(gap, "effects"), 0);
    assert_eq!(number(gap, "starts"), 0);
    assert!(!UPDATE_REACHED.with(|slot| slot.get()));
    assert!(!fix.root.join("started").exists());
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    super::super::clear_before_update();
}
