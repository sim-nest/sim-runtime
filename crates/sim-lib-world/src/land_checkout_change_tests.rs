// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::path::PathBuf;

use sim_kernel::{Datum, Symbol};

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
    assert_eq!(super::tag(&first), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&first, "reason"), "unauthorized-edit");
    assert_eq!(super::text(&first, "head"), "");
    assert_eq!(super::number(&first, "writes"), 0);
    assert_eq!(fs::read(healthy.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    let second = super::dispatch(&["sim", "land", "checkout", &healthy_path, &semantic]);
    assert_eq!(super::tag(&second), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&second, "reason"), "unauthorized-edit");
    assert_eq!(super::number(&second, "writes"), 0);
    assert_eq!(fs::read(healthy.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    let reader_gap = crate::completion::landing_original_gap(&[&selected], &[&first, &second])
        .expect("an unauthorized edit is not the landed original");
    assert_eq!(reader_gap, format!("land-original:{semantic}"));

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
    let forged_first = with_change(&bound_first, &semantic);
    let forged_second = with_change(&bound_second, &semantic);
    let forged =
        crate::completion::landing_original_gap(&[&selected], &[&forged_first, &forged_second])
            .expect("a matching id does not authorize another project's edit");
    assert_eq!(forged, format!("land-original:{semantic}"));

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

#[test]
fn a_matching_selection_writes_once() {
    let _hold = Hold::open();
    let selected = crate::succeed::run(&alpha_export(), &genuine_sentence()).expect("succession");
    let semantic = change_id(&selected);
    crate::stage_one::publish_succession(&selected).expect("publish");

    let healthy = super::repo("authorized-edit");
    super::write(&healthy, "src/a.txt", b"A\nb\nc\n");
    let path = healthy.display().to_string();
    let first = super::dispatch(&["sim", "land", "checkout", &path, &semantic]);
    assert_eq!(super::tag(&first), "world/land-checkout-v1");
    assert_eq!(super::text(&first, "reason"), "landed");
    assert_eq!(super::text(&first, "change"), semantic);
    assert_eq!(super::number(&first, "writes"), 1);
    assert_eq!(
        fs::read(healthy.join("src/a.txt")).unwrap(),
        CHOICE_POSTIMAGE
    );
    assert_eq!(
        super::text(&first, "postimage-sha256"),
        crate::land::postimage_digest(CHOICE_POSTIMAGE)
    );
    let second = super::dispatch(&["sim", "land", "checkout", &path, &semantic]);
    assert_eq!(super::text(&second, "reason"), "already-landed");
    assert_eq!(super::text(&second, "change"), semantic);
    assert_eq!(super::number(&second, "writes"), 0);
    assert!(
        crate::completion::landing_original_gap(&[&selected], &[&first, &second]).is_none(),
        "the authorized edit was not the recorded landing"
    );
    let flipped = flip_postimage(&first);
    let gap = crate::completion::landing_original_gap(&[&selected], &[&flipped, &second])
        .expect("a different postimage is not the authorized edit");
    assert_eq!(gap, format!("land-original:{semantic}"));
    super::retire(&healthy);
}

#[test]
fn a_different_selector_writes_nothing_and_earns_no_credit() {
    let edit = choice_token(CHOICE_ORIGINAL, CHOICE_INTENDED);
    let sentence = format!("file-1 {CHOICE_PROJECT} provider/widget observed {edit}");
    let _hold = Hold::open();
    let selected = crate::succeed::run(&alpha_export(), &sentence).expect("succession");
    refuse_checkout(&selected, "adverse-selector");
    assert_no_credit(&selected);
}

#[test]
fn a_different_original_writes_nothing_and_earns_no_credit() {
    let edit = choice_token("a\nb\nx\n", CHOICE_INTENDED);
    assert_ne!(edit, choice_token(CHOICE_ORIGINAL, CHOICE_INTENDED));
    let sentence = format!("file-1 {CHOICE_PROJECT} {CHOICE_SELECTOR} observed {edit}");
    let _hold = Hold::open();
    let selected = crate::succeed::run(&alpha_export(), &sentence).expect("succession");
    refuse_checkout(&selected, "adverse-original");
    assert_no_credit(&selected);
}

#[test]
fn an_omitted_id_refuses_a_different_selector_before_observation() {
    let edit = choice_token(CHOICE_ORIGINAL, CHOICE_INTENDED);
    let sentence = format!("file-1 {CHOICE_PROJECT} provider/widget observed {edit}");
    let _hold = Hold::open();
    let selected = crate::succeed::run(&alpha_export(), &sentence).expect("succession");
    refuse_omitted_id(&selected, "omitted-selector");
}

#[test]
fn an_omitted_id_refuses_a_different_original_before_observation() {
    let edit = choice_token("a\nb\nx\n", CHOICE_INTENDED);
    assert_ne!(edit, choice_token(CHOICE_ORIGINAL, CHOICE_INTENDED));
    let sentence = format!("file-1 {CHOICE_PROJECT} {CHOICE_SELECTOR} observed {edit}");
    let _hold = Hold::open();
    let selected = crate::succeed::run(&alpha_export(), &sentence).expect("succession");
    refuse_omitted_id(&selected, "omitted-original");
}

#[test]
fn an_incompatible_edit_refuses_before_mutation() {
    let edit = choice_token(CHOICE_ORIGINAL, CHOICE_INTENDED);
    let flipped = flip_hex(&edit);
    assert_ne!(flipped, edit);
    let sentence = format!("file-1 {CHOICE_PROJECT} {CHOICE_SELECTOR} observed {flipped}");
    let _hold = Hold::open();
    let selected = crate::succeed::run(&alpha_export(), &sentence).expect("succession");
    refuse_checkout(&selected, "incompatible-edit");
    assert_no_credit(&selected);
}

#[test]
fn a_named_bound_id_on_an_empty_succession_refuses_before_observation() {
    let postimage =
        super::super::drive::foreign_postimage().unwrap_or_else(|_| panic!("postimage"));
    let bound = super::super::bound_change(&postimage);
    let _hold = Hold::open();
    assert!(crate::stage_one::begin_succession());
    let text = crate::stage_one::note_records_if_open(&[])
        .expect("header")
        .expect("the open log writes its header");
    match crate::completion::landing_change(&text) {
        crate::completion::LandingChange::Unselected => {}
        other => panic!("an empty succession named a change: {other:?}"),
    }
    let adverse = super::repo("empty-named");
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
    let kept = super::repo("empty-omitted");
    super::write(&kept, "src/a.txt", b"A\nb\nc\n");
    let landed = super::dispatch(&["sim", "land", "checkout", &kept.display().to_string()]);
    assert_eq!(super::tag(&landed), "world/land-checkout-v1");
    assert_eq!(super::text(&landed, "reason"), "landed");
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(fs::read(kept.join("src/a.txt")).unwrap(), postimage);
    super::retire(&kept);
}

#[test]
fn an_unreadable_succession_refuses_before_mutation() {
    use std::os::unix::fs::PermissionsExt;

    let bound = super::super::bound_change(CHOICE_POSTIMAGE);
    let hold = Hold::open();
    let selected = crate::succeed::run(&alpha_export(), &genuine_sentence()).expect("succession");
    let semantic = change_id(&selected);
    crate::stage_one::publish_succession(&selected).expect("publish");
    let record = hold.root.join("succession-record");
    assert!(record.is_file(), "the succession record is absent");
    let mut permissions = fs::metadata(&record).expect("metadata").permissions();
    permissions.set_mode(0o644);
    fs::set_permissions(&record, permissions).expect("chmod");

    for id in [&semantic, &bound] {
        let adverse = super::repo("unreadable-succession");
        super::write(&adverse, "src/a.txt", b"A\nb\nc\n");
        let refused = super::dispatch(&[
            "sim",
            "land",
            "checkout",
            &adverse.display().to_string(),
            id,
        ]);
        assert_eq!(super::tag(&refused), "world/land-checkout-gap-v1");
        assert_eq!(super::text(&refused, "reason"), "unreadable-succession");
        assert_eq!(super::text(&refused, "head"), "");
        assert_eq!(super::number(&refused, "writes"), 0);
        assert_eq!(fs::read(adverse.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
        super::retire(&adverse);
    }
    assert!(record.is_file(), "an unreadable record was removed");
}

const CHOICE_PROJECT: &str = "alpha";
const CHOICE_SELECTOR: &str = "provider/edit";
const CHOICE_ORIGINAL: &str = "a\nb\nc\n";
const CHOICE_INTENDED: &str = "a\nb\nC\n";
const CHOICE_POSTIMAGE: &[u8] = b"A\nb\nC\n";

fn choice_token(original: &str, intended: &str) -> String {
    super::super::drive::intent_token(original, intended)
}

fn genuine_sentence() -> String {
    let edit = choice_token(CHOICE_ORIGINAL, CHOICE_INTENDED);
    format!("file-1 {CHOICE_PROJECT} {CHOICE_SELECTOR} observed {edit}")
}

fn refuse_omitted_id(selected: &Datum, name: &str) {
    crate::stage_one::publish_succession(selected).expect("publish");
    let adverse = super::repo(name);
    super::write(&adverse, "src/a.txt", b"A\nb\nc\n");
    let refused = super::dispatch(&["sim", "land", "checkout", &adverse.display().to_string()]);
    assert_eq!(super::tag(&refused), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&refused, "reason"), "unauthorized-edit");
    assert_eq!(super::text(&refused, "head"), "");
    assert_eq!(super::number(&refused, "writes"), 0);
    assert_eq!(fs::read(adverse.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    super::retire(&adverse);
}

fn refuse_checkout(selected: &Datum, name: &str) {
    let semantic = change_id(selected);
    crate::stage_one::publish_succession(selected).expect("publish");
    let adverse = super::repo(name);
    super::write(&adverse, "src/a.txt", b"A\nb\nc\n");
    let refused = super::dispatch(&[
        "sim",
        "land",
        "checkout",
        &adverse.display().to_string(),
        &semantic,
    ]);
    assert_eq!(super::tag(&refused), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&refused, "reason"), "unauthorized-edit");
    assert_eq!(super::text(&refused, "head"), "");
    assert_eq!(super::number(&refused, "writes"), 0);
    assert_eq!(fs::read(adverse.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    super::retire(&adverse);
}

fn assert_no_credit(selected: &Datum) {
    let semantic = change_id(selected);
    let digest = crate::land::postimage_digest(CHOICE_POSTIMAGE);
    let row = || Datum::Node {
        tag: Symbol::qualified("world", "land-checkout-v1"),
        fields: vec![
            (Symbol::new("change"), Datum::String(semantic.clone())),
            (
                Symbol::new("postimage-sha256"),
                Datum::String(digest.clone()),
            ),
        ],
    };
    let first = row();
    let second = row();
    let gap = crate::completion::landing_original_gap(&[selected], &[&first, &second])
        .expect("matching postimage bytes do not credit a different selection");
    assert_eq!(gap, format!("land-original:{semantic}"));
}

fn alpha_export() -> String {
    let export = EXPORT.replacen("project lantern\n", "project alpha\n", 1);
    assert!(export.contains("project alpha\n"));
    assert!(!export.contains("project lantern"));
    export
}

fn flip_hex(value: &str) -> String {
    let mut chars: Vec<char> = value.chars().collect();
    let last = chars.last_mut().expect("token");
    *last = if *last == 'a' { 'b' } else { 'a' };
    chars.into_iter().collect()
}

fn with_change(record: &Datum, change: &str) -> Datum {
    let Datum::Node { tag, fields } = record else {
        panic!("landing is not a record");
    };
    let fields = fields
        .iter()
        .map(|(symbol, value)| {
            if symbol.as_qualified_str() != "change" {
                return (symbol.clone(), value.clone());
            }
            (symbol.clone(), Datum::String(change.to_owned()))
        })
        .collect();
    Datum::Node {
        tag: tag.clone(),
        fields,
    }
}

fn flip_postimage(record: &Datum) -> Datum {
    let Datum::Node { tag, fields } = record else {
        panic!("landing is not a record");
    };
    let fields = fields
        .iter()
        .map(|(symbol, value)| {
            if symbol.as_qualified_str() != "postimage-sha256" {
                return (symbol.clone(), value.clone());
            }
            let Datum::String(text) = value else {
                panic!("postimage-sha256 is not text");
            };
            (symbol.clone(), Datum::String(flip_hex(text)))
        })
        .collect();
    Datum::Node {
        tag: tag.clone(),
        fields,
    }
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
