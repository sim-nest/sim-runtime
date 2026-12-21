// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sim_kernel::Datum;

/// Two authorized checkouts share the alpha edit and differ only by head.
///
/// The selection stays fixed. The other checkout's head is offered to the
/// writer, then that checkout's real landing pair is offered to the reader.
/// The same substitution runs in the other direction.
#[test]
fn two_genuine_checkouts_bind_the_base_head() {
    let postimage =
        super::super::drive::foreign_postimage().unwrap_or_else(|_| panic!("postimage"));
    let sentence = selection_sentence();
    let (a_root, head_a) = checkout("head-a", "base-a");
    let (b_root, head_b) = checkout("head-b", "base-b");
    assert_ne!(head_a, head_b);
    assert_eq!(committed(&a_root), super::super::BASE);
    assert_eq!(committed(&b_root), super::super::BASE);
    assert_eq!(tree_of(&a_root), tree_of(&b_root));

    let (selected_a, id_a, pair_a) = phase(&a_root, &head_a, &b_root, &sentence, &postimage);
    let (selected_b, id_b, pair_b) = phase(&b_root, &head_b, &a_root, &sentence, &postimage);
    assert_eq!(id_a, id_b);
    assert_ne!(
        field(&selected_a, "base-head"),
        field(&selected_b, "base-head")
    );
    assert_eq!(field(&selected_a, "base-head"), head_a);
    assert_eq!(field(&selected_b, "base-head"), head_b);
    assert_eq!(field(&selected_a, "selection"), sentence);
    assert_eq!(field(&selected_b, "selection"), sentence);
    for record in [&pair_a.0, &pair_a.1, &pair_b.0, &pair_b.1] {
        assert_eq!(
            super::text(record, "postimage-sha256"),
            crate::land::postimage_digest(&postimage)
        );
    }
    assert_eq!(committed(&a_root), super::super::BASE);
    assert_eq!(committed(&b_root), super::super::BASE);
    assert_eq!(super::rev_parse(&a_root), head_a);
    assert_eq!(super::rev_parse(&b_root), head_b);

    assert!(
        crate::completion::landing_original_gap(&[&selected_a], &[&pair_a.0, &pair_a.1]).is_none()
    );
    let foreign_a =
        crate::completion::landing_original_gap(&[&selected_a], &[&pair_b.0, &pair_b.1])
            .expect("B's landing does not credit A's head");
    assert_eq!(foreign_a, format!("land-original:{id_a}"));
    assert!(
        crate::completion::landing_original_gap(&[&selected_b], &[&pair_b.0, &pair_b.1]).is_none()
    );
    let foreign_b =
        crate::completion::landing_original_gap(&[&selected_b], &[&pair_a.0, &pair_a.1])
            .expect("A's landing does not credit B's head");
    assert_eq!(foreign_b, format!("land-original:{id_b}"));

    super::retire(&a_root);
    super::retire(&b_root);
}

/// The admitted head stays bound when the succession is removed or replaced
/// after observation and before the write.
#[test]
fn captured_head_ignores_a_later_succession_read() {
    let _hook = LaterHook;
    let postimage =
        super::super::drive::foreign_postimage().unwrap_or_else(|_| panic!("postimage"));
    let sentence = selection_sentence();
    let (a_root, head_a) = checkout("later-a", "later-base-a");
    let (b_root, head_b) = checkout("later-b", "later-base-b");
    assert_ne!(head_a, head_b);

    let hold_a = Hold::open();
    let selected_a = crate::succeed::run(&headed_export(&head_a), &sentence).expect("succession a");
    let id = field(&selected_a, "change-id");
    assert_eq!(id.len(), 64);
    assert_eq!(field(&selected_a, "base-head"), head_a);
    let text_a = crate::stage_one::publish_succession(&selected_a).expect("publish a");

    let hold_b = Hold::open();
    let selected_b = crate::succeed::run(&headed_export(&head_b), &sentence).expect("succession b");
    assert_eq!(field(&selected_b, "change-id"), id);
    assert_eq!(field(&selected_b, "base-head"), head_b);
    let text_b = crate::stage_one::publish_succession(&selected_b).expect("publish b");

    super::write(&a_root, "src/a.txt", super::super::FOREIGN);
    super::write(&b_root, "src/a.txt", super::super::FOREIGN);
    let dropped = land_with_later(&hold_a, &b_root, &id, None);
    expect_refusal(&dropped, &head_b, &b_root);
    let replaced = land_with_later(&hold_a, &b_root, &id, Some(hold_b.path()));
    expect_refusal(&replaced, &head_b, &b_root);

    super::write(&a_root, "src/a.txt", super::super::FOREIGN);
    let dropped_match = land_with_later(&hold_a, &a_root, &id, None);
    expect_write(&dropped_match, &head_a, &a_root, &postimage);
    super::write(&a_root, "src/a.txt", super::super::FOREIGN);
    let replaced_match = land_with_later(&hold_a, &a_root, &id, Some(hold_b.path()));
    expect_write(&replaced_match, &head_a, &a_root, &postimage);

    point(&hold_a);
    assert_eq!(
        crate::stage_one::read_succession().as_deref(),
        Some(text_a.as_str())
    );
    point(&hold_b);
    assert_eq!(
        crate::stage_one::read_succession().as_deref(),
        Some(text_b.as_str())
    );
    assert_eq!(super::rev_parse(&a_root), head_a);
    assert_eq!(super::rev_parse(&b_root), head_b);
    assert_eq!(
        fs::read(b_root.join("src/a.txt")).unwrap(),
        super::super::FOREIGN
    );
    super::retire(&a_root);
    super::retire(&b_root);
}

/// Two base heads in one open succession stop the named checkout.
#[test]
fn a_disputed_base_head_stops_before_observation() {
    let (root, head_a) = checkout("dispute-a", "dispute-base-a");
    let (other, head_b) = checkout("dispute-b", "dispute-base-b");
    let _hold = Hold::open();
    assert!(crate::stage_one::begin_succession());
    let sentence = selection_sentence();
    let first = crate::succeed::run(&headed_export(&head_a), &sentence).expect("first head");
    let second = crate::succeed::run(&headed_export(&head_b), &sentence).expect("second head");
    let id = field(&first, "change-id");
    assert_eq!(field(&second, "change-id"), id);
    assert_ne!(field(&first, "base-head"), field(&second, "base-head"));
    crate::stage_one::publish_succession(&first).expect("publish first");
    crate::stage_one::publish_succession(&second).expect("publish second");
    super::write(&root, "src/a.txt", super::super::FOREIGN);
    let refused = super::dispatch(&["sim", "land", "checkout", &root.display().to_string(), &id]);
    assert_eq!(super::tag(&refused), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&refused, "reason"), "foreign-head");
    assert_eq!(super::text(&refused, "head"), "");
    assert_eq!(super::number(&refused, "writes"), 0);
    assert_eq!(
        fs::read(root.join("src/a.txt")).unwrap(),
        super::super::FOREIGN
    );
    assert_eq!(super::rev_parse(&root), head_a);
    super::retire(&root);
    super::retire(&other);
}

fn land_with_later(admitted: &Hold, checkout: &Path, id: &str, later: Option<&Path>) -> Datum {
    point(admitted);
    arm_later(later.map(Path::to_path_buf));
    super::dispatch(&[
        "sim",
        "land",
        "checkout",
        &checkout.display().to_string(),
        id,
    ])
}

fn expect_refusal(record: &Datum, head: &str, checkout: &Path) {
    assert_eq!(super::tag(record), "world/land-checkout-gap-v1");
    assert_eq!(super::text(record, "reason"), "foreign-head");
    assert_eq!(super::text(record, "head"), head);
    assert_eq!(super::number(record, "writes"), 0);
    assert_eq!(
        fs::read(checkout.join("src/a.txt")).unwrap(),
        super::super::FOREIGN
    );
}

fn expect_write(record: &Datum, head: &str, checkout: &Path, postimage: &[u8]) {
    assert_eq!(super::tag(record), "world/land-checkout-v1");
    assert_eq!(super::text(record, "reason"), "landed");
    assert_eq!(super::text(record, "head"), head);
    assert_eq!(super::number(record, "writes"), 1);
    assert_eq!(super::text(record, "change").len(), 64);
    assert_eq!(fs::read(checkout.join("src/a.txt")).unwrap(), postimage);
}

fn point(hold: &Hold) {
    crate::stage_one::set_stage_observation_root(Some(hold.path().to_path_buf()));
}

fn arm_later(next: Option<PathBuf>) {
    LATER_ROOT.with(|slot| slot.set(next));
    super::super::fd::arm_interval(super::super::fd::Interval::BeforeHead, later_log);
}

fn later_log(_checkout: &Path) {
    let next = LATER_ROOT.with(|slot| slot.take());
    crate::stage_one::set_stage_observation_root(next);
}

thread_local! {
    static LATER_ROOT: Cell<Option<PathBuf>> = const { Cell::new(None) };
}

struct LaterHook;

impl Drop for LaterHook {
    fn drop(&mut self) {
        super::super::fd::clear_interval();
        LATER_ROOT.with(|slot| {
            slot.take();
        });
    }
}

fn phase(
    genuine: &Path,
    head: &str,
    adverse: &Path,
    sentence: &str,
    postimage: &[u8],
) -> (Datum, String, (Datum, Datum)) {
    let _hold = Hold::open();
    let selected = crate::succeed::run(&headed_export(head), sentence).expect("succession");
    let id = field(&selected, "change-id");
    assert_eq!(id.len(), 64);
    assert_eq!(field(&selected, "project"), "alpha");
    assert_eq!(field(&selected, "origin"), "registry");
    assert_eq!(field(&selected, "base-head"), head);
    assert_eq!(field(&selected, "selection"), sentence);
    assert!(
        field(&selected, "begin").contains("package sim-lib-world 0.1.1 registry"),
        "the succession did not bind the release"
    );
    crate::stage_one::publish_succession(&selected).expect("publish");

    super::write(genuine, "src/a.txt", super::super::FOREIGN);
    let path = genuine.display().to_string();
    let first = super::dispatch(&["sim", "land", "checkout", &path, &id]);
    assert_eq!(super::tag(&first), "world/land-checkout-v1");
    assert_eq!(super::text(&first, "reason"), "landed");
    assert_eq!(super::text(&first, "change"), id);
    assert_eq!(super::text(&first, "head"), head);
    assert_eq!(super::number(&first, "writes"), 1);
    assert_eq!(fs::read(genuine.join("src/a.txt")).unwrap(), postimage);
    let second = super::dispatch(&["sim", "land", "checkout", &path, &id]);
    assert_eq!(super::text(&second, "reason"), "already-landed");
    assert_eq!(super::text(&second, "change"), id);
    assert_eq!(super::text(&second, "head"), head);
    assert_eq!(super::number(&second, "writes"), 0);
    assert_eq!(fs::read(genuine.join("src/a.txt")).unwrap(), postimage);

    let adverse_head = super::rev_parse(adverse);
    super::write(adverse, "src/a.txt", super::super::FOREIGN);
    let refused = super::dispatch(&[
        "sim",
        "land",
        "checkout",
        &adverse.display().to_string(),
        &id,
    ]);
    assert_eq!(super::tag(&refused), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&refused, "reason"), "foreign-head");
    assert_eq!(super::text(&refused, "head"), adverse_head);
    assert_eq!(super::number(&refused, "writes"), 0);
    assert_eq!(
        fs::read(adverse.join("src/a.txt")).unwrap(),
        super::super::FOREIGN
    );
    assert_eq!(fs::read(genuine.join("src/a.txt")).unwrap(), postimage);
    assert_eq!(super::rev_parse(genuine), head);
    (selected, id, (first, second))
}

fn selection_sentence() -> String {
    let edit = super::super::drive::intent_token("a\nb\nc\n", "a\nb\nC\n");
    format!("file-1 alpha provider/edit observed {edit}")
}

fn headed_export(head: &str) -> String {
    format!(
        "\
export world/succession-export-v1
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project alpha
input provider/widget observed widget-body
input remote/hostile unavailable -
head {head}
"
    )
}

fn checkout(name: &str, message: &str) -> (PathBuf, String) {
    let root = super::repo(name);
    super::git(&root, &["commit", "--amend", "-m", message]);
    let head = super::rev_parse(&root);
    assert_eq!(head.len(), 40);
    (root, head)
}

fn committed(root: &Path) -> Vec<u8> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["show", "HEAD:src/a.txt"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn tree_of(root: &Path) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD^{tree}"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn field(record: &Datum, name: &str) -> String {
    let Datum::Node { fields, .. } = record else {
        panic!("record is not a node");
    };
    let found = fields
        .iter()
        .find(|(key, _)| key.as_qualified_str() == name)
        .unwrap_or_else(|| panic!("missing {name}"));
    let Datum::String(text) = &found.1 else {
        panic!("{name} is not text");
    };
    text.clone()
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

    fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        crate::stage_one::set_stage_observation_root(None);
        let _ = fs::remove_dir_all(&self.root);
    }
}
