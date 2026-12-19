// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::path::PathBuf;

use sim_kernel::Datum;

#[test]
fn an_unrelated_change_does_not_land() {
    let postimage =
        super::super::drive::foreign_postimage().unwrap_or_else(|_| panic!("postimage"));
    let bound = super::super::bound_change(&postimage);
    let unrelated = if bound.starts_with('0') {
        "f".repeat(64)
    } else {
        "0".repeat(64)
    };
    assert_ne!(unrelated, bound);
    assert_eq!(unrelated.len(), 64);

    let healthy = super::repo("bound-change");
    super::write(&healthy, "src/a.txt", b"A\nb\nc\n");
    let landed = super::dispatch(&[
        "sim",
        "land",
        "checkout",
        &healthy.display().to_string(),
        &bound,
    ]);
    assert_eq!(super::tag(&landed), "world/land-checkout-v1");
    assert_eq!(super::text(&landed, "reason"), "landed");
    assert_eq!(super::text(&landed, "change"), bound);
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(fs::read(healthy.join("src/a.txt")).unwrap(), postimage);
    super::retire(&healthy);

    let adverse = super::repo("unrelated-change");
    super::write(&adverse, "src/a.txt", b"A\nb\nc\n");
    let refused = super::dispatch(&[
        "sim",
        "land",
        "checkout",
        &adverse.display().to_string(),
        &unrelated,
    ]);
    assert_eq!(super::tag(&refused), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&refused, "reason"), "unrelated-change");
    assert_eq!(super::number(&refused, "writes"), 0);
    assert_eq!(fs::read(adverse.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    super::retire(&adverse);
}

#[test]
fn a_selected_succession_records_its_change_and_refuses_another() {
    crate::stage_one::set_stage_observation_root(None);
    let postimage =
        super::super::drive::foreign_postimage().unwrap_or_else(|_| panic!("postimage"));
    let bound = super::super::bound_change(&postimage);
    let plain = super::repo("plain-bound");
    super::write(&plain, "src/a.txt", b"A\nb\nc\n");
    let plain_path = plain.display().to_string();
    let bound_first = super::dispatch(&["sim", "land", "checkout", &plain_path, &bound]);
    let bound_second = super::dispatch(&["sim", "land", "checkout", &plain_path, &bound]);
    assert_eq!(super::tag(&bound_first), "world/land-checkout-v1");
    assert_eq!(super::text(&bound_first, "change"), bound);
    assert_eq!(super::number(&bound_first, "writes"), 1);
    assert_eq!(super::text(&bound_second, "reason"), "already-landed");
    assert_eq!(super::text(&bound_second, "change"), bound);
    assert_eq!(super::number(&bound_second, "writes"), 0);
    super::retire(&plain);

    let _hold = Hold::open();
    let selected = crate::succeed::run(EXPORT, SHADE).expect("succession");
    let semantic = change_id(&selected);
    assert_ne!(semantic, bound);
    let published = crate::stage_one::publish_succession(&selected).expect("publish");
    match crate::completion::landing_change(&published) {
        crate::completion::LandingChange::Selected(id) => assert_eq!(id, semantic),
        other => panic!("succession did not select its change id: {other:?}"),
    }

    let healthy = super::repo("semantic-change");
    super::write(&healthy, "src/a.txt", b"A\nb\nc\n");
    let healthy_path = healthy.display().to_string();
    let first = super::dispatch(&["sim", "land", "checkout", &healthy_path, &semantic]);
    assert_eq!(super::tag(&first), "world/land-checkout-v1");
    assert_eq!(super::text(&first, "reason"), "landed");
    assert_eq!(super::text(&first, "change"), semantic);
    assert_eq!(super::number(&first, "writes"), 1);
    assert_eq!(fs::read(healthy.join("src/a.txt")).unwrap(), postimage);
    let second = super::dispatch(&["sim", "land", "checkout", &healthy_path, &semantic]);
    assert_eq!(super::tag(&second), "world/land-checkout-v1");
    assert_eq!(super::text(&second, "reason"), "already-landed");
    assert_eq!(super::text(&second, "change"), semantic);
    assert_eq!(super::number(&second, "writes"), 0);
    assert_eq!(fs::read(healthy.join("src/a.txt")).unwrap(), postimage);
    assert!(
        crate::completion::landing_original_gap(&[&selected], &[&first, &second]).is_none(),
        "the succession change was not the recorded landing"
    );

    let adverse = super::repo("semantic-other");
    super::write(&adverse, "src/a.txt", b"A\nb\nc\n");
    let refused = super::dispatch(&[
        "sim",
        "land",
        "checkout",
        &adverse.display().to_string(),
        &bound,
    ]);
    assert_eq!(super::tag(&refused), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&refused, "reason"), "unrelated-change");
    assert_eq!(super::text(&refused, "head"), "");
    assert_eq!(super::number(&refused, "writes"), 0);
    assert_eq!(fs::read(adverse.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    super::retire(&adverse);
    super::retire(&healthy);

    let gap = crate::completion::landing_original_gap(&[&selected], &[&bound_first, &bound_second])
        .expect("a bound landing is a different original");
    assert_eq!(gap, format!("land-original:{semantic}"));

    assert!(crate::stage_one::begin_succession());
    let other = crate::succeed::run(EXPORT, LAMP).expect("other succession");
    let other_id = change_id(&other);
    assert_ne!(other_id, semantic);
    let conflicted_log =
        crate::stage_one::publish_succession(&other).expect("append the other succession");
    match crate::completion::landing_change(&conflicted_log) {
        crate::completion::LandingChange::Disputed => {}
        other_state => panic!("disagreeing succession ids stayed selectable: {other_state:?}"),
    }
    let conflicted = super::repo("conflict-change");
    super::write(&conflicted, "src/a.txt", b"A\nb\nc\n");
    let conflicted_path = conflicted.display().to_string();
    let blocked = super::dispatch(&["sim", "land", "checkout", &conflicted_path, &semantic]);
    assert_eq!(super::tag(&blocked), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&blocked, "reason"), "unrelated-change");
    assert_eq!(super::text(&blocked, "head"), "");
    assert_eq!(super::number(&blocked, "writes"), 0);
    assert_eq!(
        fs::read(conflicted.join("src/a.txt")).unwrap(),
        b"A\nb\nc\n"
    );
    let blocked_other = super::dispatch(&["sim", "land", "checkout", &conflicted_path, &other_id]);
    assert_eq!(super::tag(&blocked_other), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&blocked_other, "reason"), "unrelated-change");
    assert_eq!(super::text(&blocked_other, "head"), "");
    assert_eq!(super::number(&blocked_other, "writes"), 0);
    assert_eq!(
        fs::read(conflicted.join("src/a.txt")).unwrap(),
        b"A\nb\nc\n"
    );
    super::retire(&conflicted);
}

const EXPORT: &str = "\
export world/succession-export-v1
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project lantern
input provider/widget observed widget-body
input remote/hostile unavailable -
";

const SHADE: &str = "shade-1 lantern provider/shade observed shade-next";
const LAMP: &str = "lamp-2 lantern provider/shade observed shade-other";

fn change_id(record: &Datum) -> String {
    let Datum::Node { tag, fields } = record else {
        panic!("succession is not a record");
    };
    assert_eq!(tag.as_qualified_str(), "world/succession-v1");
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != "change-id" {
            continue;
        }
        let Datum::String(id) = value else {
            panic!("change-id is not text");
        };
        assert!(found.replace(id.clone()).is_none(), "repeated change-id");
    }
    found.expect("change-id")
}

struct Hold {
    root: PathBuf,
}

impl Hold {
    fn open() -> Self {
        let root = crate::converge::native_store::private_hold_dir();
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        Self { root }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        crate::stage_one::set_stage_observation_root(None);
        let _ = fs::remove_dir_all(&self.root);
    }
}
