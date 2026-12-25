// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Two owner-issued selections stay distinct at the reader.
//!
//! Each selection is a succeed row for its own observed edit. The submission
//! carries that row's project, change, and selection. The expected artifact
//! is the producer postimage of the selection held fixed. The other
//! selection's landing, or only its postimage, refuses `land-original` and
//! `support-3`. Only its convergence refuses `converge-original`. Both
//! directions. An invalidate record for the same id is a different law. An
//! unnamed native read does not keep the preserve credit.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sim_kernel::Datum;

use crate::command::{WorldCommandLib, dispatch_argv};

const TEST: &str = "completion::tests::linux_stage_lines::issued_selections::two_owner_issued_selections_swap_apart";
const SECOND_ORIGINAL: &str = "a\nb\nc\n";
const SECOND_INTENDED: &str = "a\nB\nc\n";

#[test]
fn two_owner_issued_selections_swap_apart() {
    if let Ok(role) = std::env::var("SIM_WORLD_ISSUED_CHILD") {
        match role.as_str() {
            "converge" => child_converge(),
            other => panic!("unknown issued child {other}"),
        }
        return;
    }
    let alpha_token = crate::land::intent_token("a\nb\nc\n", "a\nb\nC\n");
    let second_token = crate::land::intent_token(SECOND_ORIGINAL, SECOND_INTENDED);
    assert_ne!(alpha_token, second_token);
    let alpha_image = crate::land::authorized_postimage("alpha", "provider/edit", &alpha_token)
        .expect("alpha postimage");
    let second_image = crate::land::authorized_postimage("alpha", "provider/edit", &second_token)
        .expect("second postimage");
    assert_ne!(alpha_image, second_image);
    assert_ne!(second_image, b"A\nb\nc\n");
    assert_ne!(
        crate::land::bound_change(&alpha_image),
        crate::land::bound_change(&second_image)
    );

    let alpha = succeed(&alpha_token);
    let second = succeed(&second_token);
    let alpha_id = field(&alpha, "change-id");
    let second_id = field(&second, "change-id");
    assert_ne!(alpha_id, second_id);
    assert!(semantic(&alpha_id), "{alpha_id}");
    assert!(semantic(&second_id), "{second_id}");
    assert_ne!(alpha_id, crate::land::bound_change(&alpha_image));
    assert_ne!(alpha_id, crate::land::bound_change(&second_image));
    assert_ne!(second_id, crate::land::bound_change(&alpha_image));
    assert_ne!(second_id, crate::land::bound_change(&second_image));
    let alpha_digest = crate::land::postimage_digest(&alpha_image);
    let second_digest = crate::land::postimage_digest(&second_image);
    assert_ne!(alpha_digest, second_digest);
    let alpha_sentence = issued_sentence(&alpha_token);
    let second_sentence = issued_sentence(&second_token);
    assert_eq!(field(&alpha, "selection"), alpha_sentence);
    assert_eq!(field(&second, "selection"), second_sentence);

    let alpha_land = land_published(&alpha, &alpha_id, &alpha_image);
    let second_land = land_published(&second, &second_id, &second_image);
    assert_eq!(line_field(&alpha_land[0], "postimage-sha256"), alpha_digest);
    assert_eq!(
        line_field(&second_land[0], "postimage-sha256"),
        second_digest
    );
    let pairs = converge_pairs(&alpha_id, &second_id);
    let alpha_converge = &pairs.preserve[&alpha_id];
    let second_converge = &pairs.preserve[&second_id];

    let alpha_log = submission(&alpha_sentence, &alpha_id, alpha_converge, &alpha_land);
    let second_log = submission(&second_sentence, &second_id, second_converge, &second_land);
    assert_carried(&alpha_log, &alpha_sentence, &alpha_id);
    assert_carried(&second_log, &second_sentence, &second_id);
    assert_credit(&judge(&alpha_log, &alpha_digest, &alpha_sentence));
    assert_credit(&judge(&second_log, &second_digest, &second_sentence));
    assert_eq!(
        reason_set(&judge(
            &submission(&alpha_sentence, &alpha_id, alpha_converge, &second_land),
            &alpha_digest,
            &alpha_sentence,
        )),
        vec![format!("land-original:{alpha_id}"), "support-3".to_owned()]
    );
    let alpha_edit = postimage_only(&alpha_land, &alpha_digest, &second_digest);
    assert_eq!(line_field(&alpha_edit[0], "change"), alpha_id);
    assert_eq!(line_field(&alpha_edit[1], "change"), alpha_id);
    assert_eq!(
        line_field(&alpha_edit[0], "postimage-sha256"),
        second_digest
    );
    assert_eq!(
        reason_set(&judge(
            &submission(&alpha_sentence, &alpha_id, alpha_converge, &alpha_edit),
            &alpha_digest,
            &alpha_sentence,
        )),
        vec![format!("land-original:{alpha_id}"), "support-3".to_owned()]
    );
    assert_eq!(
        reason_set(&judge(
            &submission(&alpha_sentence, &alpha_id, second_converge, &alpha_land),
            &alpha_digest,
            &alpha_sentence,
        )),
        vec![format!("converge-original:{alpha_id}")]
    );
    assert_eq!(
        reason_set(&judge(
            &submission(&second_sentence, &second_id, second_converge, &alpha_land),
            &second_digest,
            &second_sentence,
        )),
        vec![format!("land-original:{second_id}"), "support-3".to_owned()]
    );
    let second_edit = postimage_only(&second_land, &second_digest, &alpha_digest);
    assert_eq!(line_field(&second_edit[0], "change"), second_id);
    assert_eq!(
        line_field(&second_edit[0], "postimage-sha256"),
        alpha_digest
    );
    assert_eq!(
        reason_set(&judge(
            &submission(&second_sentence, &second_id, second_converge, &second_edit),
            &second_digest,
            &second_sentence,
        )),
        vec![format!("land-original:{second_id}"), "support-3".to_owned()]
    );
    assert_eq!(
        reason_set(&judge(
            &submission(&second_sentence, &second_id, alpha_converge, &second_land),
            &second_digest,
            &second_sentence,
        )),
        vec![format!("converge-original:{second_id}")]
    );

    let invalidated = replace_first(&alpha_log, "#(world/converge-v1 ", &pairs.invalidate);
    assert_eq!(
        reason_set(&judge(&invalidated, &alpha_digest, &alpha_sentence)),
        vec![format!("converge-original:{alpha_id}")]
    );
    let unnamed = replace_first(&alpha_log, "#(world/converge-v1 ", &pairs.unnamed);
    assert_eq!(
        reason_set(&judge(&unnamed, &alpha_digest, &alpha_sentence)),
        vec![
            format!("converge-original:{alpha_id}"),
            "second-pass-work".to_owned()
        ]
    );
    // Preserve replayed, native spelling missing: the second
    // converge row is the unnamed gap, so zero work is not
    // bound to a law that never ran.
    let native_missing = replace_second(&alpha_log, "#(world/converge-v1 ", &pairs.unnamed);
    assert_eq!(
        reason_set(&judge(&native_missing, &alpha_digest, &alpha_sentence)),
        vec![
            format!("converge-original:{alpha_id}"),
            "second-pass-work".to_owned()
        ]
    );
}

struct IssuedPairs {
    preserve: std::collections::BTreeMap<String, [String; 2]>,
    invalidate: String,
    unnamed: String,
}

fn succeed(token: &str) -> Datum {
    let sentence = format!("file-1 alpha provider/edit observed {token}");
    let record = crate::succeed::run(&project_export(), &sentence).expect("succession");
    assert_eq!(field(&record, "project"), "alpha");
    assert!(semantic(&field(&record, "change-id")));
    record
}

fn project_export() -> String {
    "\
export world/succession-export-v1
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project alpha
input provider/widget observed widget-body
input remote/hostile unavailable -
"
    .to_owned()
}

fn land_published(selected: &Datum, id: &str, postimage: &[u8]) -> [String; 2] {
    let _hold = Hold::open();
    crate::stage_one::publish_succession(selected).expect("publish");
    let (root, _head) = headed_checkout(id);
    let _remove = Remove(root.parent().expect("parent").to_path_buf());
    land_checkout(&root, id, postimage)
}

fn land_checkout(root: &Path, id: &str, postimage: &[u8]) -> [String; 2] {
    fs::write(root.join("src/a.txt"), b"A\nb\nc\n").expect("foreign");
    let path = root.display().to_string();
    let digest = crate::land::postimage_digest(postimage);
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
    assert_eq!(fs::read(root.join("src/a.txt")).unwrap(), postimage);
    [
        crate::command::render(&first),
        crate::command::render(&second),
    ]
}

fn issued_sentence(token: &str) -> String {
    format!("file-1 alpha provider/edit observed {token}")
}

fn submission(sentence: &str, change: &str, converge: &[String; 2], land: &[String; 2]) -> String {
    let mut log = super::super::linux_native_tests::succession_log(true);
    let fixture = first_field(&log, "#(world/succession-v1 ", "change-id");
    assert_ne!(fixture, change, "the fixture already is this original");
    log = log.replace(&fixture, change);
    let fixture_selection = "drift9a bramble provider/marker observed marker-next";
    assert!(log.contains(fixture_selection));
    log = log.replace(fixture_selection, sentence);
    log = log.replace("(change \"drift9a\")", "(change \"file-1\")");
    log = log.replace("(recovered \"drift9a\")", "(recovered \"file-1\")");
    log = log.replace("(selection \"", "(project \"alpha\") (selection \"");
    log = log.replace("(project \"bramble\")", "(project \"alpha\")");
    assert!(!log.contains(fixture_selection));
    assert!(!log.contains("bramble"));
    log = replace_lines(&log, "#(world/converge-v1 ", converge);
    replace_lines(&log, "#(world/land-checkout-v1 ", land)
}

fn postimage_only(lines: &[String; 2], from: &str, to: &str) -> [String; 2] {
    let needle = format!("(postimage-sha256 \"{from}\")");
    let replacement = format!("(postimage-sha256 \"{to}\")");
    let mut out = lines.clone();
    for line in &mut out {
        assert_eq!(line.matches(&needle).count(), 1, "{line}");
        assert_eq!(line_field(line, "observed-sha256"), from);
        let next = line.replacen(&needle, &replacement, 1);
        assert_eq!(line_field(&next, "change"), line_field(line, "change"));
        assert_eq!(line_field(&next, "postimage-sha256"), to);
        assert_eq!(line_field(&next, "observed-sha256"), from);
        *line = next;
    }
    out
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

fn replace_first(log: &str, prefix: &str, line: &str) -> String {
    let mut replaced = false;
    let mut out = String::new();
    for row in log.lines() {
        if !replaced && row.starts_with(prefix) {
            out.push_str(line);
            replaced = true;
        } else {
            out.push_str(row);
        }
        out.push('\n');
    }
    assert!(replaced, "the log did not contain {prefix}");
    out
}

fn replace_second(log: &str, prefix: &str, line: &str) -> String {
    let mut seen = 0;
    let mut replaced = false;
    let mut out = String::new();
    for row in log.lines() {
        if row.starts_with(prefix) {
            seen += 1;
            if seen == 2 {
                out.push_str(line);
                out.push('\n');
                replaced = true;
                continue;
            }
        }
        out.push_str(row);
        out.push('\n');
    }
    assert!(replaced, "the log did not contain two {prefix} rows");
    out
}

fn judge(log: &str, artifact: &str, selection: &str) -> String {
    crate::completion::native_bundle_from_log(log).expect("submission parses");
    let mut inputs = super::inputs_for(log);
    inputs.0.human_selection = selection.to_owned();
    inputs.1.artifacts[0].postimage = artifact.to_owned();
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
    assert!(!line.contains("support-3"), "{line}");
}

fn assert_carried(log: &str, sentence: &str, id: &str) {
    let succession = log
        .lines()
        .find(|line| line.starts_with("#(world/succession-v1 "))
        .expect("succession");
    assert_eq!(line_field(succession, "project"), "alpha");
    assert_eq!(line_field(succession, "selection"), sentence);
    assert_eq!(line_field(succession, "change"), "file-1");
    assert_eq!(line_field(succession, "change-id"), id);
    let fresh = log
        .lines()
        .find(|line| line.starts_with("#(world/fresh-v1 "))
        .expect("fresh");
    assert_eq!(line_field(fresh, "project"), "alpha");
    assert_eq!(line_field(fresh, "compared"), sentence);
    assert_eq!(line_field(fresh, "recovered"), "file-1");
    assert_eq!(line_field(fresh, "change"), "file-1");
}

fn reason_set(line: &str) -> Vec<String> {
    let Some(rest) = line.strip_prefix("REFUSE ") else {
        assert!(line.starts_with("CREDIT "), "{line}");
        return Vec::new();
    };
    if rest.is_empty() {
        return Vec::new();
    }
    rest.split('|').map(str::to_owned).collect()
}

fn converge_pairs(alpha: &str, second: &str) -> IssuedPairs {
    let root = journal_root();
    let _remove = Remove(root.clone());
    let stdout = spawn(&root, alpha, second);
    let mut preserve = std::collections::BTreeMap::new();
    for id in [alpha, second] {
        let preserved = marker(&stdout, &format!("ISSUED_PRESERVE {id} "));
        let native = marker(&stdout, &format!("ISSUED_NATIVE {id} "));
        assert!(preserved.starts_with("#(world/converge-v1 "), "{preserved}");
        assert_eq!(line_field(&preserved, "case"), "preserve", "{preserved}");
        assert_eq!(line_field(&preserved, "invokes"), "5", "{preserved}");
        assert_eq!(line_field(&preserved, "change"), id, "{preserved}");
        assert_eq!(line_field(&native, "case"), "native", "{native}");
        assert_eq!(line_field(&native, "invokes"), "0", "{native}");
        assert_eq!(line_field(&native, "effects"), "0", "{native}");
        assert_eq!(line_field(&native, "change"), id, "{native}");
        preserve.insert((*id).to_owned(), [preserved, native]);
    }
    let invalidate = marker(&stdout, &format!("ISSUED_INVALIDATE {alpha} "));
    assert!(
        invalidate.starts_with("#(world/converge-v1 "),
        "{invalidate}"
    );
    assert_eq!(
        line_field(&invalidate, "case"),
        "invalidate",
        "{invalidate}"
    );
    assert_eq!(line_field(&invalidate, "change"), alpha, "{invalidate}");
    let unnamed = marker(&stdout, "ISSUED_UNNAMED ");
    assert!(unnamed.starts_with("#(world/converge-gap-v1 "), "{unnamed}");
    assert_eq!(
        line_field(&unnamed, "reason"),
        "native-uncommitted",
        "{unnamed}"
    );
    IssuedPairs {
        preserve,
        invalidate,
        unnamed,
    }
}

fn child_converge() {
    let joined = std::env::var("SIM_WORLD_ISSUED_CHANGES").expect("changes");
    let ids = joined.split(',').collect::<Vec<_>>();
    let alpha = ids[0];
    for id in &ids {
        let preserved = dispatch(&["sim", "converge", "preserve", id]);
        let native = dispatch(&["sim", "converge", "native", id]);
        println!(
            "ISSUED_PRESERVE {id} {}",
            crate::command::render(&preserved)
        );
        println!("ISSUED_NATIVE {id} {}", crate::command::render(&native));
    }
    let invalidated = dispatch(&["sim", "converge", "invalidate", alpha]);
    println!(
        "ISSUED_INVALIDATE {alpha} {}",
        crate::command::render(&invalidated)
    );
    let unnamed = dispatch(&["sim", "converge", "native"]);
    println!("ISSUED_UNNAMED {}", crate::command::render(&unnamed));
}

fn spawn(native_dir: &Path, alpha: &str, second: &str) -> String {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_ISSUED_CHILD", "converge")
        .env("SIM_WORLD_ISSUED_CHANGES", format!("{alpha},{second}"))
        .env("SIM_WORLD_NATIVE_DIR", native_dir)
        .env_remove("SIM_WORLD_DISTINCT_CHILD")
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

fn headed_checkout(name: &str) -> (PathBuf, String) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let parent = target_dir().join(format!("lc11-issued-{name}-{nanos}"));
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
    git(&root, &["commit", "--amend", "-m", "issued"]);
    let head = rev_parse(&root);
    assert_eq!(head.len(), 40, "{head}");
    (root, head)
}

fn journal_root() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = target_dir().join(format!("lc11-issued-journal-{nanos}"));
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

fn semantic(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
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
