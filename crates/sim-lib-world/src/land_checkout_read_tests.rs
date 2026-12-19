// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The land command's second read is what completion can name.

use std::path::PathBuf;

use sim_kernel::{Datum, Symbol};

#[test]
fn the_land_command_keeps_the_second_read_for_this_succession() {
    let root = crate::converge::native_store::private_hold_dir();
    let _clear = Clear(root.clone());
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    assert!(crate::stage_one::begin_succession());
    crate::stage_one::publish_succession(&succession_row()).expect("succession");
    let repo = super::repo("retain-read");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    std::fs::create_dir(repo.join("generated")).unwrap();
    super::write(&repo, "generated/out.txt", b"gen\n");
    let landed = super::land(&repo);
    assert_eq!(
        super::tag(&landed),
        "world/land-checkout-v1",
        "{}",
        super::text(&landed, "reason")
    );
    assert_eq!(super::text(&landed, "reason"), "landed");
    let log = crate::stage_one::read_succession().expect("log");
    let occurrence = crate::succeed::occurrence_of(&log);
    let rows = crate::completion::artifacts_for_occurrence(&occurrence);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].owner, super::text(&landed, "head"));
    assert_eq!(rows[0].postimage, super::text(&landed, "observed-sha256"));
    let other = "0123456789abcdef".repeat(4);
    assert!(crate::completion::artifacts_for_occurrence(&other).is_empty());
    let first = occurrence;
    crate::stage_one::publish_succession(&later_row()).expect("later succession");
    let later_log = crate::stage_one::read_succession().expect("later log");
    let later = crate::succeed::occurrence_of(&later_log);
    assert_ne!(later, first);
    let kept = crate::completion::artifacts_for_occurrence(&later);
    assert_eq!(
        kept.len(),
        1,
        "a later append on this log dropped the land read"
    );
    assert_eq!(kept[0].owner, super::text(&landed, "head"));
    assert_eq!(kept[0].postimage, super::text(&landed, "observed-sha256"));
    assert!(crate::completion::artifacts_for_occurrence(&first).is_empty());
    let elsewhere = crate::converge::native_store::private_hold_dir();
    crate::stage_one::set_stage_observation_root(Some(elsewhere.clone()));
    assert!(crate::stage_one::begin_succession());
    crate::stage_one::publish_succession(&later_row()).expect("other log");
    let other_log = crate::stage_one::read_succession().expect("other log");
    let other_occurrence = crate::succeed::occurrence_of(&other_log);
    assert!(
        crate::completion::artifacts_for_occurrence(&other_occurrence).is_empty(),
        "a different log saw the land read"
    );
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    let _ = std::fs::remove_dir_all(&elsewhere);
    let again = super::land(&repo);
    assert_eq!(
        super::tag(&again),
        "world/land-checkout-v1",
        "{}",
        super::text(&again, "reason")
    );
    let after = crate::stage_one::read_succession().expect("landed later");
    let landed_later = crate::succeed::occurrence_of(&after);
    assert_ne!(landed_later, later);
    assert_ne!(landed_later, first);
    let later_rows = crate::completion::artifacts_for_occurrence(&landed_later);
    assert_eq!(later_rows.len(), 1);
    assert_eq!(later_rows[0].owner, super::text(&again, "head"));
    assert_eq!(
        later_rows[0].postimage,
        super::text(&again, "observed-sha256")
    );
    assert!(crate::completion::artifacts_for_occurrence(&later).is_empty());
    assert!(crate::completion::artifacts_for_occurrence(&first).is_empty());
    super::retire(&repo);
}

fn later_row() -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "succession-v1"),
        fields: vec![(Symbol::new("marker"), Datum::String("later".to_owned()))],
    }
}

fn succession_row() -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "succession-v1"),
        fields: Vec::new(),
    }
}

struct Clear(PathBuf);

impl Drop for Clear {
    fn drop(&mut self) {
        crate::stage_one::set_stage_observation_root(None);
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
