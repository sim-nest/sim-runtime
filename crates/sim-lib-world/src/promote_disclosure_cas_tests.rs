// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::PathBuf;
use std::process::Command;

use super::{disclose, git, number, refuse, rev, rows, text, with_remote};

std::thread_local! {
    static ADVANCE: std::cell::RefCell<Option<(PathBuf, String)>> =
        const { std::cell::RefCell::new(None) };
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
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
}
