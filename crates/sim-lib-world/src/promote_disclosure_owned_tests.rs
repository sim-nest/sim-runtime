// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;

use super::{disclose, git, number, refuse, rev, rows, text, with_remote};

std::thread_local! {
    static PAUSED: std::cell::RefCell<Option<Paused>> = const { std::cell::RefCell::new(None) };
    static INNER_SPAWNS: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static HELD_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    static HELD_SEEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static GRANT_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

struct Paused {
    root: PathBuf,
    bare: PathBuf,
    older: String,
    head: String,
}

fn finish_other_then_restore() {
    let Some(paused) = PAUSED.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    let record = disclose(&paused.root);
    let fields = rows(&record, "world/promote-disclose-v1");
    assert_eq!(number(fields, "starts"), 1);
    assert_eq!(number(fields, "effects"), 1);
    assert_eq!(super::super::git_scan::update_spawns(), 1);
    INNER_SPAWNS.with(|slot| slot.set(super::super::git_scan::update_spawns()));
    assert_eq!(rev(&paused.bare, "refs/heads/trunk"), paused.head);
    assert_eq!(
        std::fs::read(paused.root.join("started")).unwrap(),
        b"started\n"
    );
    assert!(!paused.root.join("attempt").exists());
    git(
        &paused.bare,
        &["update-ref", "refs/heads/trunk", &paused.older],
    );
    assert_eq!(rev(&paused.bare, "refs/heads/trunk"), paused.older);
    HELD_ROOT.with(|slot| *slot.borrow_mut() = Some(paused.root));
    super::super::arm_during_history(observe_held_start);
}

fn observe_held_start() {
    let Some(root) = HELD_ROOT.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    let attempt = std::fs::read_to_string(root.join("attempt")).expect("attempt");
    assert!(attempt.starts_with("refs/heads/trunk\n"), "{attempt}");
    assert_eq!(std::fs::read(root.join("started")).unwrap(), b"started\n");
    HELD_SEEN.with(|slot| slot.set(true));
}

struct ClearPause;

impl Drop for ClearPause {
    fn drop(&mut self) {
        super::super::clear_before_update();
        super::super::clear_during_history();
        PAUSED.with(|slot| *slot.borrow_mut() = None);
        HELD_ROOT.with(|slot| *slot.borrow_mut() = None);
        HELD_SEEN.with(|slot| slot.set(false));
        INNER_SPAWNS.with(|slot| slot.set(0));
    }
}

#[test]
fn a_paused_disclose_does_not_repeat_a_finished_start() {
    let _clear = ClearPause;
    let (fix, bare, older) = with_remote("owned-paused");
    let head = rev(&fix.repo(), "HEAD");
    assert_ne!(older, head);
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    PAUSED.with(|slot| {
        *slot.borrow_mut() = Some(Paused {
            root: fix.root.clone(),
            bare: bare.clone(),
            older: older.clone(),
            head: head.clone(),
        });
    });
    super::super::arm_before_update(finish_other_then_restore);
    let record = disclose(&fix.root);
    let gap = rows(&record, "world/promote-disclose-gap-v1");
    assert_eq!(text(gap, "reason"), "unchecked-disclosure");
    assert_eq!(number(gap, "starts"), 0);
    assert_eq!(number(gap, "effects"), 0);
    assert_eq!(INNER_SPAWNS.with(|slot| slot.get()), 1);
    assert!(HELD_SEEN.with(|slot| slot.get()));
    assert_eq!(super::super::git_scan::update_spawns(), 0);
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    assert_ne!(rev(&bare, "refs/heads/trunk"), head);
    assert_eq!(
        std::fs::read(fix.root.join("started")).unwrap(),
        b"started\n"
    );
    assert!(!fix.root.join("attempt").exists());
}

fn rewrite_grant() {
    let Some(root) = GRANT_ROOT.with(|slot| slot.borrow_mut().take()) else {
        return;
    };
    let attempt = std::fs::read_to_string(root.join("attempt")).expect("attempt");
    assert!(attempt.starts_with("refs/heads/trunk\n"), "{attempt}");
    assert_eq!(
        std::fs::read(root.join("observed/grant")).unwrap(),
        b"grant-1\n"
    );
    std::fs::write(root.join("observed/grant"), "grant-2\n").unwrap();
}

struct ClearHistory;

impl Drop for ClearHistory {
    fn drop(&mut self) {
        super::super::clear_during_history();
        GRANT_ROOT.with(|slot| *slot.borrow_mut() = None);
    }
}

#[test]
fn a_grant_change_during_the_held_history_scan_keeps_the_admission() {
    let _clear = ClearHistory;
    let (fix, bare, older) = with_remote("owned-grant");
    let head = rev(&fix.repo(), "HEAD");
    assert_ne!(older, head);
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    GRANT_ROOT.with(|slot| *slot.borrow_mut() = Some(fix.root.clone()));
    super::super::arm_during_history(rewrite_grant);
    refuse(&fix, "changed-grant");
    assert_eq!(rev(&bare, "refs/heads/trunk"), older);
    assert_ne!(rev(&bare, "refs/heads/trunk"), head);
    assert!(!fix.root.join("attempt").exists());
    assert!(!fix.root.join("started").exists());
    assert_eq!(super::super::git_scan::update_spawns(), 0);
}
