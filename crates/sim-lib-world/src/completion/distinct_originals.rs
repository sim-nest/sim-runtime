// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Distinct originals stay distinct at the installed reader.
//!
//! The semantic succession and the bound change of the same postimage are
//! different originals. Substituting the other original's landing refuses
//! `land-original` and leaves convergence credited. Substituting its
//! convergence refuses `converge-original` and leaves the landing credited.
//! The same swaps run in the other direction. An absent landing, a foreign
//! head, an unnamed law, and a different project each add only their own
//! refusal. Every judged submission parses.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sim_kernel::Datum;

use crate::command::{WorldCommandLib, dispatch_argv};

const TEST: &str = "completion::tests::linux_stage_lines::distinct_originals::distinct_genuine_ids_swap_landing_and_convergence_apart";
const FIXTURE_SELECTION: &str =
    "(selection \"drift9a bramble provider/marker observed marker-next\")";

#[test]
fn distinct_genuine_ids_swap_landing_and_convergence_apart() {
    if let Ok(role) = std::env::var("SIM_WORLD_DISTINCT_CHILD") {
        match role.as_str() {
            "converge" => child_converge(),
            other => panic!("unknown distinct child {other}"),
        }
        return;
    }
    let token = crate::land::intent_token("a\nb\nc\n", "a\nb\nC\n");
    let postimage = crate::land::authorized_postimage("alpha", "provider/edit", &token)
        .expect("alpha postimage");
    let digest = crate::land::postimage_digest(&postimage);
    let semantic = succeed_project("alpha", None, &token);
    let semantic_id = field(&semantic, "change-id");
    let bound_id = crate::land::bound_change(&postimage);
    assert_ne!(semantic_id, bound_id, "the two originals share one id");
    assert_eq!(semantic_id.len(), 64);
    assert_eq!(bound_id.len(), 64);

    let semantic_land = land_published(&semantic, &semantic_id, &postimage, &digest);
    let bound_land = land_absent(&bound_id, &postimage, &digest);
    assert_eq!(
        line_field(&semantic_land[0], "postimage-sha256"),
        line_field(&bound_land[0], "postimage-sha256")
    );
    let pairs = converge_pairs(&[&semantic_id, &bound_id]);
    let semantic_converge = &pairs[0];
    let bound_converge = &pairs[1];

    let semantic_log = submission(&semantic_id, semantic_converge, &semantic_land);
    let bound_log = submission(&bound_id, bound_converge, &bound_land);
    assert_credit(&judge(&semantic_log));
    assert_credit(&judge(&bound_log));
    assert_eq!(
        reason_set(&judge(&submission(
            &semantic_id,
            semantic_converge,
            &bound_land
        ))),
        vec![format!("land-original:{semantic_id}")]
    );
    assert_eq!(
        reason_set(&judge(&submission(
            &semantic_id,
            bound_converge,
            &semantic_land
        ))),
        vec![format!("converge-original:{semantic_id}")]
    );
    assert_eq!(
        reason_set(&judge(&submission(
            &bound_id,
            bound_converge,
            &semantic_land
        ))),
        vec![format!("land-original:{bound_id}")]
    );
    assert_eq!(
        reason_set(&judge(&submission(
            &bound_id,
            semantic_converge,
            &bound_land
        ))),
        vec![format!("converge-original:{bound_id}")]
    );

    absent_landing(&semantic_log, &semantic_id);
    unnamed_law(&semantic_log, &semantic_id);
    different_law(&semantic_log, &semantic_id);
    foreign_head(&semantic_id, semantic_converge, &token, &postimage, &digest);
    different_project(
        &semantic,
        &semantic_id,
        semantic_converge,
        &semantic_land,
        &token,
    );
}

fn absent_landing(credit: &str, id: &str) {
    let mut log = String::new();
    for line in credit.lines() {
        if line.starts_with("#(world/land-checkout-v1 ") {
            continue;
        }
        log.push_str(line);
        log.push('\n');
    }
    assert!(
        !log.contains("#(world/land-checkout-v1 "),
        "the landing rows stayed"
    );
    let mut expected = vec![
        format!("land-original:{id}"),
        "support-2".to_owned(),
        "support-3".to_owned(),
        "support-4".to_owned(),
    ];
    expected.sort();
    assert_eq!(reason_set(&judge(&log)), expected, "{log}");
}

fn unnamed_law(credit: &str, id: &str) {
    // The fresh comparison names this same sentence. The refusal is the unnamed law.
    let selection = "drift9a bramble";
    let log = insert_project(credit, "bramble")
        .replace(FIXTURE_SELECTION, &format!("(selection \"{selection}\")"))
        .replace(
            "(compared \"drift9a bramble provider/marker observed marker-next\")",
            &format!("(compared \"{selection}\")"),
        );
    assert!(log.contains("(project \"bramble\")"), "{log}");
    assert!(
        log.contains(&format!("(selection \"{selection}\")")),
        "{log}"
    );
    assert!(!log.contains(FIXTURE_SELECTION), "{log}");
    assert_eq!(
        reason_set(&judge_bound(&log, Some(selection))),
        vec![format!("land-original:{id}")],
        "{log}"
    );
}

fn different_law(credit: &str, id: &str) {
    let log = insert_project(credit, "bramble");
    assert!(log.contains(FIXTURE_SELECTION), "{log}");
    assert_eq!(
        reason_set(&judge(&log)),
        vec![format!("land-original:{id}")],
        "{log}"
    );
}

fn foreign_head(
    semantic_id: &str,
    converge: &[String; 2],
    token: &str,
    postimage: &[u8],
    digest: &str,
) {
    let (a_root, head_a) = headed_checkout("reader-a", "reader-base-a");
    let (b_root, head_b) = headed_checkout("reader-b", "reader-base-b");
    assert_ne!(head_a, head_b);
    let _remove_a = Remove(a_root.parent().expect("parent").to_path_buf());
    let _remove_b = Remove(b_root.parent().expect("parent").to_path_buf());

    let hold_a = Hold::open();
    let selected_a = succeed_project("alpha", Some(&head_a), token);
    assert_eq!(field(&selected_a, "change-id"), semantic_id);
    assert_eq!(field(&selected_a, "base-head"), head_a);
    let rendered_a = crate::command::render(&selected_a);
    assert!(rendered_a.contains("base-head"), "{rendered_a}");
    crate::stage_one::publish_succession(&selected_a).expect("publish a");
    let pair_a = land_checkout(&a_root, semantic_id, postimage, digest);
    assert_eq!(line_field(&pair_a[0], "head"), head_a);

    let hold_b = Hold::open();
    let selected_b = succeed_project("alpha", Some(&head_b), token);
    assert_eq!(field(&selected_b, "change-id"), semantic_id);
    assert_eq!(field(&selected_b, "base-head"), head_b);
    crate::stage_one::publish_succession(&selected_b).expect("publish b");
    let pair_b = land_checkout(&b_root, semantic_id, postimage, digest);
    assert_eq!(line_field(&pair_b[0], "head"), head_b);
    drop(hold_b);
    drop(hold_a);

    let matched = headed_submission(&selected_a, converge, &pair_a);
    let foreign = headed_submission(&selected_a, converge, &pair_b);
    let matched_reasons = reason_set(&judge(&matched));
    let foreign_reasons = reason_set(&judge(&foreign));
    assert!(
        !matched_reasons
            .iter()
            .any(|reason| reason.starts_with("land-original:")
                || reason.starts_with("converge-original:")),
        "matching head lost credit\n{matched_reasons:?}"
    );
    let mut added = foreign_reasons
        .iter()
        .filter(|reason| !matched_reasons.contains(reason))
        .cloned()
        .collect::<Vec<_>>();
    added.sort();
    assert_eq!(
        added,
        vec![format!("land-original:{semantic_id}")],
        "{foreign_reasons:?}\n{matched_reasons:?}"
    );
    let restored = headed_submission(&selected_b, converge, &pair_b);
    let reversed = headed_submission(&selected_b, converge, &pair_a);
    let restored_reasons = reason_set(&judge(&restored));
    let reversed_reasons = reason_set(&judge(&reversed));
    let mut reverse_added = reversed_reasons
        .iter()
        .filter(|reason| !restored_reasons.contains(reason))
        .cloned()
        .collect::<Vec<_>>();
    reverse_added.sort();
    assert_eq!(
        reverse_added,
        vec![format!("land-original:{semantic_id}")],
        "{reversed_reasons:?}\n{restored_reasons:?}"
    );
}

fn different_project(
    alpha: &Datum,
    semantic_id: &str,
    converge: &[String; 2],
    land: &[String; 2],
    token: &str,
) {
    let beta = succeed_project("beta", None, token);
    assert_eq!(field(&beta, "change-id"), semantic_id);
    assert_eq!(field(&beta, "project"), "beta");
    assert_ne!(field(&beta, "selection"), field(alpha, "selection"));
    let alpha_log = headed_submission(alpha, converge, land);
    let beta_log = headed_submission(&beta, converge, land);
    let alpha_reasons = reason_set(&judge(&alpha_log));
    let beta_reasons = reason_set(&judge(&beta_log));
    assert!(
        !alpha_reasons
            .iter()
            .any(|reason| reason.starts_with("land-original:")
                || reason.starts_with("converge-original:")),
        "alpha lost credit\n{alpha_reasons:?}"
    );
    let mut added = beta_reasons
        .iter()
        .filter(|reason| !alpha_reasons.contains(reason))
        .cloned()
        .collect::<Vec<_>>();
    added.sort();
    assert_eq!(
        added,
        vec![format!("land-original:{semantic_id}")],
        "beta transferred the landing\n{beta_reasons:?}\n{alpha_reasons:?}"
    );
}

fn succeed_project(project: &str, head: Option<&str>, token: &str) -> Datum {
    let sentence = format!("file-1 {project} provider/edit observed {token}");
    let record =
        crate::succeed::run(&project_export(project, head), &sentence).expect("succession");
    assert_eq!(
        field(&record, "project"),
        project,
        "{}",
        crate::command::render(&record)
    );
    assert_eq!(field(&record, "change-id").len(), 64);
    record
}

fn project_export(project: &str, head: Option<&str>) -> String {
    let head_line = match head {
        Some(head) => format!("head {head}\n"),
        None => String::new(),
    };
    format!(
        "\
export world/succession-export-v1
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project {project}
input provider/widget observed widget-body
input remote/hostile unavailable -
{head_line}"
    )
}

fn land_published(selected: &Datum, id: &str, postimage: &[u8], digest: &str) -> [String; 2] {
    let _hold = Hold::open();
    crate::stage_one::publish_succession(selected).expect("publish");
    let (root, _head) = headed_checkout("semantic-land", "semantic-base");
    let _remove = Remove(root.parent().expect("parent").to_path_buf());
    land_checkout(&root, id, postimage, digest)
}

fn land_absent(id: &str, postimage: &[u8], digest: &str) -> [String; 2] {
    let _hold = Hold::open();
    let (root, _head) = headed_checkout("bound-land", "bound-base");
    let _remove = Remove(root.parent().expect("parent").to_path_buf());
    land_checkout(&root, id, postimage, digest)
}

fn land_checkout(root: &Path, id: &str, postimage: &[u8], digest: &str) -> [String; 2] {
    fs::write(root.join("src/a.txt"), b"A\nb\nc\n").expect("foreign");
    let path = root.display().to_string();
    let first = dispatch(&["sim", "land", "checkout", &path, id]);
    let second = dispatch(&["sim", "land", "checkout", &path, id]);
    assert_eq!(
        text(&first, "reason"),
        "landed",
        "{}",
        crate::command::render(&first)
    );
    assert_eq!(number(&first, "writes"), "1");
    assert_eq!(text(&first, "change"), id);
    assert_eq!(text(&first, "postimage-sha256"), digest);
    assert_eq!(text(&second, "reason"), "already-landed");
    assert_eq!(number(&second, "writes"), "0");
    assert_eq!(text(&second, "change"), id);
    assert_eq!(text(&second, "head"), text(&first, "head"));
    assert_eq!(fs::read(root.join("src/a.txt")).unwrap(), postimage);
    [
        crate::command::render(&first),
        crate::command::render(&second),
    ]
}

fn headed_submission(selected: &Datum, converge: &[String; 2], land: &[String; 2]) -> String {
    let id = field(selected, "change-id");
    let log = submission(&id, converge, land);
    let line = crate::command::render(selected);
    assert!(line.starts_with("#(world/succession-v1 "), "{line}");
    assert!(!line.contains('\n'), "{line}");
    replace_lines(&log, "#(world/succession-v1 ", &[line.clone(), line])
}

fn submission(change: &str, converge: &[String; 2], land: &[String; 2]) -> String {
    let mut log = super::super::linux_native_tests::succession_log(true);
    let fixture = first_field(&log, "#(world/succession-v1 ", "change-id");
    assert_ne!(fixture, change, "the fixture already is this original");
    log = log.replace(&fixture, change);
    log = replace_lines(&log, "#(world/converge-v1 ", converge);
    replace_lines(&log, "#(world/land-checkout-v1 ", land)
}

fn insert_project(log: &str, project: &str) -> String {
    log.replace(
        "#(world/succession-v1 ",
        &format!("#(world/succession-v1 (project \"{project}\") "),
    )
}

fn replace_lines(log: &str, prefix: &str, lines: &[String; 2]) -> String {
    let mut replaced = 0;
    let mut out = String::new();
    for line in log.lines() {
        if replaced < 2 && line.starts_with(prefix) {
            out.push_str(&lines[replaced]);
            replaced += 1;
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    assert_eq!(replaced, 2, "the log did not contain two {prefix} rows");
    out
}

fn judge(log: &str) -> String {
    judge_bound(log, None)
}

fn judge_bound(log: &str, selection: Option<&str>) -> String {
    crate::completion::native_bundle_from_log(log).expect("submission parses");
    let mut inputs = super::inputs_for(log);
    if let Some(selection) = selection {
        inputs.0.human_selection = selection.to_owned();
    }
    if let Some(line) = log
        .lines()
        .find(|line| line.starts_with("#(world/land-checkout-v1 "))
    {
        inputs.1.artifacts[0].postimage = line_field(line, "postimage-sha256");
    }
    let first = derive(&inputs);
    let second = derive(&inputs);
    assert_eq!(first, second, "the repeated derivation changed");
    first
}

fn derive(
    inputs: &(
        crate::completion::SelectedRoadmap,
        crate::completion::RebuiltExecution,
        crate::completion::EvidenceCatalog,
        crate::completion::CheckerCatalog,
        Vec<crate::completion::AuthorityTransfer>,
    ),
) -> String {
    match crate::completion::derive_completion(
        &inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4,
    ) {
        Ok(seal) => {
            assert_eq!(seal.domain, crate::completion::SealDomain::LinuxNative);
            assert_eq!(seal.linux_supports(), Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
            assert_eq!(seal.claims.len(), 25);
            format!("CREDIT {}", seal.digest.value)
        }
        Err(gaps) => {
            let mut reasons = gaps.into_iter().map(|gap| gap.reason).collect::<Vec<_>>();
            reasons.sort();
            reasons.dedup();
            format!("REFUSE {}", reasons.join("|"))
        }
    }
}

fn assert_credit(line: &str) {
    assert!(line.starts_with("CREDIT "), "{line}");
    assert!(!line.contains("converge-original:"), "{line}");
    assert!(!line.contains("land-original:"), "{line}");
}

fn reason_set(line: &str) -> Vec<String> {
    if let Some(rest) = line.strip_prefix("REFUSE ") {
        if rest.is_empty() {
            return Vec::new();
        }
        return rest.split('|').map(str::to_owned).collect();
    }
    assert!(line.starts_with("CREDIT "), "{line}");
    Vec::new()
}

fn converge_pairs(ids: &[&str]) -> Vec<[String; 2]> {
    let root = journal_root();
    let _remove = Remove(root.clone());
    let stdout = spawn(&root, ids);
    ids.iter()
        .map(|id| {
            let preserved = marker(&stdout, &format!("DISTINCT_PRESERVE {id} "));
            let native = marker(&stdout, &format!("DISTINCT_NATIVE {id} "));
            assert_eq!(line_field(&preserved, "case"), "preserve", "{preserved}");
            assert_eq!(line_field(&preserved, "invokes"), "5", "{preserved}");
            assert_eq!(line_field(&preserved, "change"), *id, "{preserved}");
            assert_eq!(line_field(&native, "case"), "native", "{native}");
            assert_eq!(line_field(&native, "invokes"), "0", "{native}");
            assert_eq!(line_field(&native, "effects"), "0", "{native}");
            assert_eq!(line_field(&native, "change"), *id, "{native}");
            [preserved, native]
        })
        .collect()
}

fn child_converge() {
    let joined = std::env::var("SIM_WORLD_DISTINCT_CHANGES").expect("changes");
    for id in joined.split(',') {
        let preserved = dispatch(&["sim", "converge", "preserve", id]);
        let native = dispatch(&["sim", "converge", "native", id]);
        println!(
            "DISTINCT_PRESERVE {id} {}",
            crate::command::render(&preserved)
        );
        println!("DISTINCT_NATIVE {id} {}", crate::command::render(&native));
    }
}

fn spawn(native_dir: &Path, ids: &[&str]) -> String {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_DISTINCT_CHILD", "converge")
        .env("SIM_WORLD_DISTINCT_CHANGES", ids.join(","))
        .env("SIM_WORLD_NATIVE_DIR", native_dir)
        .env_remove("SIM_WORLD_ORIGINAL_CHILD")
        .stdin(Stdio::null());
    let output = command.output().expect("fresh process");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "fresh converge process failed\n{stdout}\n{stderr}"
    );
    stdout
}

fn headed_checkout(name: &str, message: &str) -> (PathBuf, String) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let parent = target_dir().join(format!("lc11-distinct-{name}-{nanos}"));
    let _ = fs::remove_dir_all(&parent);
    let root = parent.join("checkout");
    let provisioned = dispatch(&["sim", "land", "provision", &root.display().to_string()]);
    let rendered = crate::command::render(&provisioned);
    assert_eq!(line_field(&rendered, "reason"), "provisioned", "{rendered}");
    fs::create_dir_all(root.join("src")).expect("src");
    git(&root, &["init", "-b", "main"]);
    git(&root, &["config", "user.email", "bo@idipsum.se"]);
    git(&root, &["config", "user.name", "Bo Herlin"]);
    fs::write(root.join("src/a.txt"), b"a\nb\nc\n").expect("base");
    git(&root, &["add", "src/a.txt"]);
    git(&root, &["commit", "-m", "base"]);
    fs::write(root.join("dirt.txt"), b"keep\n").expect("dirt");
    fs::create_dir(root.join("generated")).expect("generated");
    fs::write(root.join("generated/out.txt"), b"gen\n").expect("generated file");
    git(&root, &["commit", "--amend", "-m", message]);
    let head = rev_parse(&root);
    assert_eq!(head.len(), 40, "{head}");
    (root, head)
}

fn journal_root() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = target_dir().join(format!("lc11-distinct-journal-{nanos}"));
    fs::create_dir(&dir).expect("journal root");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    dir
}

fn target_dir() -> PathBuf {
    let base = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    fs::create_dir_all(&base).expect("target");
    fs::canonicalize(&base).expect("canonical target")
}

fn dispatch(args: &[&str]) -> Datum {
    let lib = WorldCommandLib::new().expect("world command");
    let argv = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    dispatch_argv(&lib, &argv).unwrap_or_else(|error| panic!("{error}\n{args:?}"))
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
        .expect("git");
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
        .expect("rev-parse");
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .expect("head")
        .trim()
        .to_owned()
}

fn marker(stdout: &str, prefix: &str) -> String {
    let (_, rest) = stdout
        .split_once(prefix)
        .unwrap_or_else(|| panic!("missing {prefix}\n{stdout}"));
    rest.lines().next().unwrap_or(rest).trim().to_owned()
}

fn first_field(log: &str, prefix: &str, name: &str) -> String {
    let line = log
        .lines()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"));
    line_field(line, name)
}

fn line_field(line: &str, name: &str) -> String {
    let record = crate::deliver::parse_datum(line).unwrap_or_else(|| panic!("unreadable {line}"));
    text(&record, name)
}

fn field(record: &Datum, name: &str) -> String {
    text(record, name)
}

fn text(record: &Datum, name: &str) -> String {
    let Datum::Node { fields, .. } = record else {
        panic!("record is not a node");
    };
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        assert!(found.is_none(), "repeated {name}");
        found = Some(value);
    }
    match found {
        Some(Datum::String(value)) => value.clone(),
        Some(Datum::Number(value)) => value.canonical.clone(),
        _ => panic!("missing {name}"),
    }
}

fn number(record: &Datum, name: &str) -> String {
    text(record, name)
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

struct Remove(PathBuf);

impl Drop for Remove {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
