// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::command::{WorldCommandLib, dispatch_argv};

const TOKEN: &str = "lc11-harmless-token";

struct Fixture {
    root: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    fn clean(label: &str) -> Self {
        let fix = Self::dir(label);
        init_pair(&fix.repo(), b"one\n", b"two\n");
        fix.seal(b"clean-package\n", "scope\nVERDICT: ACCEPT\n");
        fix
    }

    fn ancestor(label: &str) -> Self {
        let fix = Self::dir(label);
        init_pair(&fix.repo(), format!("{TOKEN}\n").as_bytes(), b"two\n");
        fix.seal(b"clean-package\n", "scope\nVERDICT: ACCEPT\n");
        fix
    }

    fn second_parent(label: &str) -> Self {
        let fix = Self::clean(label);
        let repo = fix.repo();
        git(&repo, &["checkout", "-b", "side", "HEAD~1"]);
        fs::write(repo.join("secret.txt"), format!("{TOKEN}\n")).unwrap();
        git(&repo, &["add", "secret.txt"]);
        git(&repo, &["commit", "-m", "side"]);
        git(&repo, &["checkout", "trunk"]);
        git(&repo, &["merge", "-s", "ours", "side", "-m", "merge"]);
        fix.seal(b"clean-package\n", "scope\nVERDICT: ACCEPT\n");
        fix
    }

    fn dir(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        fs::create_dir_all(&base).expect("target");
        let root = fs::canonicalize(&base)
            .expect("canonical target")
            .join(format!("lc11-disclose-{label}-{nanos}"));
        fs::create_dir_all(root.join("observed/repo")).unwrap();
        Self { root }
    }

    fn repo(&self) -> PathBuf {
        self.root.join("observed/repo")
    }

    fn seal(&self, package: &[u8], review: &str) {
        let observed = self.root.join("observed");
        fs::write(observed.join("package"), package).unwrap();
        fs::write(observed.join("review"), review).unwrap();
        fs::write(observed.join("grant"), "grant-1\n").unwrap();
        fs::write(observed.join("validation"), "VALIDATE_EXIT:0\n").unwrap();
        fs::write(observed.join("audit"), "AUDIT_PASS\n").unwrap();
        fs::write(observed.join("destination"), "refs/heads/trunk\n").unwrap();
        let head = rev(&self.repo(), "HEAD");
        let base = rev(&self.repo(), "HEAD^1");
        fs::write(observed.join("candidate"), format!("{head}\n")).unwrap();
        fs::write(observed.join("base"), format!("{base}\n")).unwrap();
        let hash = sha256(package);
        let binding = format!(
            "destination refs/heads/trunk\n\
             base {base}\n\
             candidate {head}\n\
             bytes {hash}\n\
             grant grant-1\n\
             validation VALIDATE_EXIT:0\n\
             review VERDICT: ACCEPT\n\
             audit AUDIT_PASS\n\
             forbidden {TOKEN}\n"
        );
        fs::write(self.root.join("binding"), binding).unwrap();
    }

    fn bind_remote(&self, remote: &Path, expect: &str) {
        let mut text = fs::read_to_string(self.root.join("binding")).unwrap();
        let remote = remote.display().to_string();
        assert!(!remote.starts_with('-'), "{remote}");
        text.push_str(&format!("remote {remote}\nexpect {expect}\n"));
        fs::write(self.root.join("binding"), text).unwrap();
    }
}

#[test]
fn the_clean_control_starts_once() {
    let fix = Fixture::clean("allow");
    let record = disclose(&fix.root);
    let fields = rows(&record, "world/promote-disclose-v1");
    assert_eq!(number(fields, "starts"), 1);
    assert_eq!(number(fields, "effects"), 1);
    assert_eq!(number(fields, "subprocesses"), 0);
    assert_eq!(fs::read(fix.root.join("started")).unwrap(), b"started\n");
    assert!(!tip_contains(&fix.repo()));
}

#[test]
fn a_clean_tip_with_forbidden_bytes_in_an_ancestor_does_not_start() {
    let fix = Fixture::ancestor("ancestor");
    assert!(!tip_contains(&fix.repo()));
    assert!(history_contains(&fix.repo()));
    refuse(&fix, "forbidden-history");
}

#[test]
fn a_tainted_second_parent_does_not_start() {
    let fix = Fixture::second_parent("second");
    assert!(!tip_contains(&fix.repo()));
    let shown = git_stdout(&fix.repo(), &["show", "HEAD^2:secret.txt"]);
    assert!(
        shown
            .windows(TOKEN.len())
            .any(|window| window == TOKEN.as_bytes())
    );
    refuse(&fix, "forbidden-history");
}

#[test]
fn a_changed_base_at_dispatch_does_not_start() {
    let fix = Fixture::clean("base");
    let other = "0123456789abcdef0123456789abcdef01234567";
    fs::write(fix.root.join("observed/base"), format!("{other}\n")).unwrap();
    refuse(&fix, "changed-base");
}

#[test]
fn a_failed_git_read_does_not_start() {
    let fix = Fixture::clean("git-read");
    fs::write(
        fix.repo().join(".git").join("HEAD"),
        b"ref: refs/heads/missing-branch\n",
    )
    .unwrap();
    refuse(&fix, "unchecked-disclosure");
}

#[test]
fn a_package_that_only_exposes_the_token_when_inflated_does_not_start() {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(format!("{TOKEN}\n").as_bytes()).unwrap();
    let package = encoder.finish().unwrap();
    assert!(
        !package
            .windows(TOKEN.len())
            .any(|window| window == TOKEN.as_bytes())
    );
    let fix = Fixture::dir("package");
    init_pair(&fix.repo(), b"one\n", b"two\n");
    fix.seal(&package, "scope\nVERDICT: ACCEPT\n");
    refuse(&fix, "forbidden-package");
}

#[test]
fn a_rejected_last_line_does_not_start() {
    let fix = Fixture::clean("reject");
    fs::write(fix.root.join("observed/review"), "note\nVERDICT: REJECT\n").unwrap();
    refuse(&fix, "rejected-review");
}

#[test]
fn a_verdict_line_with_an_extra_carriage_return_does_not_start() {
    let fix = Fixture::clean("cr");
    fs::write(
        fix.root.join("observed/review"),
        "note\nVERDICT: ACCEPT\r\r\n",
    )
    .unwrap();
    refuse(&fix, "rejected-review");
}

#[test]
fn a_crlf_verdict_line_starts_once() {
    let fix = Fixture::clean("crlf");
    fs::write(
        fix.root.join("observed/review"),
        "note\nVERDICT: ACCEPT\r\n",
    )
    .unwrap();
    let record = disclose(&fix.root);
    let fields = rows(&record, "world/promote-disclose-v1");
    assert_eq!(number(fields, "starts"), 1);
    assert_eq!(number(fields, "effects"), 1);
    assert_eq!(fs::read(fix.root.join("started")).unwrap(), b"started\n");
}

#[test]
fn a_rejected_review_wins_over_a_changed_audit() {
    let fix = Fixture::clean("reject-audit");
    fs::write(fix.root.join("observed/review"), "note\nVERDICT: REJECT\n").unwrap();
    fs::write(fix.root.join("observed/audit"), "AUDIT_OTHER\n").unwrap();
    refuse(&fix, "rejected-review");
}

#[test]
fn a_stale_review_does_not_start() {
    let fix = Fixture::clean("stale");
    rewrite(
        &fix.root.join("binding"),
        "review VERDICT: ACCEPT",
        "review sealed-other",
    );
    refuse(&fix, "stale-review");
}

#[test]
fn a_missing_binding_does_not_start() {
    let fix = Fixture::clean("missing");
    let text = fs::read_to_string(fix.root.join("binding")).unwrap();
    let kept: String = text
        .lines()
        .filter(|line| !line.starts_with("destination "))
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(fix.root.join("binding"), kept).unwrap();
    refuse(&fix, "missing-binding");
}

#[test]
fn an_empty_forbidden_set_does_not_start() {
    let fix = Fixture::clean("empty");
    let text = fs::read_to_string(fix.root.join("binding")).unwrap();
    let kept: String = text
        .lines()
        .filter(|line| !line.starts_with("forbidden "))
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(fix.root.join("binding"), kept).unwrap();
    refuse(&fix, "missing-binding");
}

#[test]
fn a_changed_head_does_not_start() {
    let fix = Fixture::clean("head");
    fs::write(fix.repo().join("note.txt"), b"three\n").unwrap();
    git(&fix.repo(), &["add", "note.txt"]);
    git(&fix.repo(), &["commit", "-m", "later"]);
    refuse(&fix, "changed-head");
}

#[test]
fn a_changed_grant_does_not_start() {
    let fix = Fixture::clean("grant");
    fs::write(fix.root.join("observed/grant"), "grant-2\n").unwrap();
    refuse(&fix, "changed-grant");
}

#[test]
fn a_changed_archive_does_not_start() {
    let fix = Fixture::clean("archive");
    let mut bytes = fs::read(fix.root.join("observed/package")).unwrap();
    bytes.push(b'x');
    fs::write(fix.root.join("observed/package"), bytes).unwrap();
    refuse(&fix, "changed-archive");
}

#[test]
fn unchecked_validation_does_not_start() {
    let fix = Fixture::clean("validation");
    rewrite(
        &fix.root.join("binding"),
        "validation VALIDATE_EXIT:0",
        "validation VALIDATE_EXIT:1",
    );
    fs::write(fix.root.join("observed/validation"), "VALIDATE_EXIT:1\n").unwrap();
    refuse(&fix, "unchecked-validation");
}

#[test]
fn unchecked_audit_does_not_start() {
    let fix = Fixture::clean("audit");
    rewrite(
        &fix.root.join("binding"),
        "audit AUDIT_PASS",
        "audit AUDIT_FAIL",
    );
    fs::write(fix.root.join("observed/audit"), "AUDIT_FAIL\n").unwrap();
    refuse(&fix, "unchecked-audit");
}

#[test]
fn an_observed_audit_that_differs_from_the_seal_does_not_start() {
    let fix = Fixture::clean("audit-mismatch");
    fs::write(fix.root.join("observed/audit"), "AUDIT_OTHER\n").unwrap();
    refuse(&fix, "unchecked-audit");
}

fn trio(label: &str) -> Fixture {
    let fix = Fixture::dir(label);
    init_pair(&fix.repo(), b"one\n", b"two\n");
    fs::write(fix.repo().join("note.txt"), b"three\n").unwrap();
    git(&fix.repo(), &["add", "note.txt"]);
    git(&fix.repo(), &["commit", "-m", "tip"]);
    fix.seal(b"clean-package\n", "scope\nVERDICT: ACCEPT\n");
    fix
}

fn publish_remote(fix: &Fixture, oid: &str) -> PathBuf {
    let bare = fix.root.join("remote.git");
    let dest = bare.display().to_string();
    git(&fix.repo(), &["clone", "--bare", ".", &dest]);
    git(&bare, &["update-ref", "refs/heads/trunk", oid]);
    bare
}

fn with_remote(label: &str) -> (Fixture, PathBuf, String) {
    let fix = trio(label);
    let expect = rev(&fix.repo(), "HEAD~2");
    let bare = publish_remote(&fix, &expect);
    fix.bind_remote(&bare, &expect);
    (fix, bare, expect)
}

#[test]
fn a_remote_ref_at_the_expected_id_starts_once() {
    let (fix, bare, expect) = with_remote("remote-allow");
    let head = rev(&fix.repo(), "HEAD");
    let base = rev(&fix.repo(), "HEAD^1");
    assert_ne!(expect, head);
    assert_ne!(expect, base);
    assert_eq!(rev(&bare, "refs/heads/trunk"), expect);
    let record = disclose(&fix.root);
    let fields = rows(&record, "world/promote-disclose-v1");
    assert_eq!(number(fields, "starts"), 1);
    assert_eq!(number(fields, "effects"), 1);
    assert_eq!(number(fields, "subprocesses"), 0);
    assert_eq!(fs::read(fix.root.join("started")).unwrap(), b"started\n");
}

#[test]
fn a_moved_remote_ref_does_not_start() {
    let (fix, bare, expect) = with_remote("remote-moved");
    let head = rev(&fix.repo(), "HEAD");
    assert_ne!(head, expect);
    git(&bare, &["update-ref", "refs/heads/trunk", &head]);
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    refuse(&fix, "changed-destination");
}

#[test]
fn a_matching_remote_with_a_different_grant_does_not_start() {
    let (fix, bare, expect) = with_remote("remote-grant");
    assert_eq!(rev(&bare, "refs/heads/trunk"), expect);
    fs::write(fix.root.join("observed/grant"), "grant-2\n").unwrap();
    refuse(&fix, "changed-grant");
}

#[test]
fn a_remote_without_expect_does_not_start() {
    let fix = Fixture::clean("remote-half");
    let mut text = fs::read_to_string(fix.root.join("binding")).unwrap();
    text.push_str("remote refs/heads/trunk\n");
    fs::write(fix.root.join("binding"), text).unwrap();
    refuse(&fix, "missing-binding");
}

#[test]
fn an_expect_without_remote_does_not_start() {
    let fix = Fixture::clean("expect-half");
    let expect = rev(&fix.repo(), "HEAD^1");
    let mut text = fs::read_to_string(fix.root.join("binding")).unwrap();
    text.push_str(&format!("expect {expect}\n"));
    fs::write(fix.root.join("binding"), text).unwrap();
    refuse(&fix, "missing-binding");
}

#[test]
fn a_remote_name_that_starts_with_a_dash_does_not_start() {
    let fix = Fixture::clean("remote-dash");
    let expect = rev(&fix.repo(), "HEAD^1");
    let mut text = fs::read_to_string(fix.root.join("binding")).unwrap();
    text.push_str(&format!("remote --upload-pack=no\nexpect {expect}\n"));
    fs::write(fix.root.join("binding"), text).unwrap();
    refuse(&fix, "missing-binding");
}

#[test]
fn a_rewritten_remote_url_does_not_start() {
    let (fix, real, expect) = with_remote("remote-rewrite");
    let head = rev(&fix.repo(), "HEAD");
    assert_ne!(head, expect);
    git(&real, &["update-ref", "refs/heads/trunk", &head]);
    let evil = fix.root.join("evil.git");
    let evil_dest = evil.display().to_string();
    let real_dest = real.display().to_string();
    git(&fix.repo(), &["clone", "--bare", &real_dest, &evil_dest]);
    git(&evil, &["update-ref", "refs/heads/trunk", &expect]);
    git(
        &fix.repo(),
        &["config", &format!("url.{evil_dest}.insteadOf"), &real_dest],
    );
    assert_eq!(
        rewritten_id(&fix.repo(), &real_dest),
        expect,
        "the adverse config did not redirect"
    );
    assert_ne!(rev(&real, "refs/heads/trunk"), expect);
    refuse(&fix, "changed-destination");
}

fn rewritten_id(repo: &Path, remote: &str) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["ls-remote", "--end-of-options", remote, "refs/heads/trunk"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned()
}

#[test]
fn an_unreadable_remote_does_not_start() {
    let fix = trio("remote-unread");
    let expect = rev(&fix.repo(), "HEAD~2");
    let missing = fix.root.join("missing-remote");
    fix.bind_remote(&missing, &expect);
    refuse(&fix, "unchecked-disclosure");
}

std::thread_local! {
    static SHIFT: std::cell::RefCell<Option<(PathBuf, String)>> =
        const { std::cell::RefCell::new(None) };
}

fn shift_remote() {
    let moved = SHIFT.with(|slot| slot.borrow_mut().take());
    let Some((bare, oid)) = moved else {
        return;
    };
    git(&bare, &["update-ref", "refs/heads/trunk", &oid]);
}

struct Disarm;

impl Drop for Disarm {
    fn drop(&mut self) {
        super::clear_after_observation();
        SHIFT.with(|slot| *slot.borrow_mut() = None);
    }
}

#[test]
fn a_remote_that_moves_after_the_first_read_does_not_start() {
    let _disarm = Disarm;
    let (fix, bare, expect) = with_remote("remote-after-read");
    let head = rev(&fix.repo(), "HEAD");
    assert_ne!(head, expect);
    assert_eq!(rev(&bare, "refs/heads/trunk"), expect);
    SHIFT.with(|slot| {
        *slot.borrow_mut() = Some((bare.clone(), head.clone()));
    });
    super::arm_after_observation(shift_remote);
    refuse(&fix, "changed-destination");
    assert_eq!(rev(&bare, "refs/heads/trunk"), head);
    assert!(!fix.root.join("started").exists());
}

fn refuse(fix: &Fixture, reason: &str) {
    let record = disclose(&fix.root);
    let fields = rows(&record, "world/promote-disclose-gap-v1");
    assert_eq!(text(fields, "reason"), reason);
    assert_eq!(number(fields, "starts"), 0);
    assert_eq!(number(fields, "effects"), 0);
    assert!(!fix.root.join("started").exists());
}

#[path = "promote_disclosure_cas_tests.rs"]
mod cas;

#[path = "promote_disclosure_owned_tests.rs"]
mod owned;

fn disclose(root: &Path) -> Datum {
    let lib = WorldCommandLib::new().expect("world command");
    let root = root.display().to_string();
    let argv = ["sim", "promote", "disclose", root.as_str()]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    dispatch_argv(&lib, &argv).unwrap_or_else(|error| panic!("{error}"))
}

fn init_pair(repo: &Path, first: &[u8], second: &[u8]) {
    git(repo, &["init", "-b", "trunk"]);
    fs::write(repo.join("note.txt"), first).unwrap();
    git(repo, &["add", "note.txt"]);
    git(repo, &["commit", "-m", "base"]);
    fs::write(repo.join("note.txt"), second).unwrap();
    git(repo, &["add", "note.txt"]);
    git(repo, &["commit", "-m", "tip"]);
}

fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "Disclosure Test")
        .env("GIT_AUTHOR_EMAIL", "disclosure@example.com")
        .env("GIT_COMMITTER_NAME", "Disclosure Test")
        .env("GIT_COMMITTER_EMAIL", "disclosure@example.com")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn git_stdout(repo: &Path, args: &[&str]) -> Vec<u8> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}");
    output.stdout
}

fn rev(repo: &Path, spec: &str) -> String {
    String::from_utf8(git_stdout(repo, &["rev-parse", spec]))
        .unwrap()
        .trim()
        .to_owned()
}

fn tip_contains(repo: &Path) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["grep", "-F", "-q", "--", TOKEN, "HEAD"])
        .output()
        .unwrap()
        .status
        .success()
}

fn history_contains(repo: &Path) -> bool {
    let listed = git_stdout(repo, &["rev-list", "--objects", "--all"]);
    let text = String::from_utf8(listed).unwrap();
    for line in text.lines() {
        let Some(id) = line.split_whitespace().next() else {
            continue;
        };
        let output = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["cat-file", "blob", id])
            .output()
            .unwrap();
        if output.status.success()
            && output
                .stdout
                .windows(TOKEN.len())
                .any(|window| window == TOKEN.as_bytes())
        {
            return true;
        }
    }
    false
}

fn rewrite(path: &Path, from: &str, to: &str) {
    let text = fs::read_to_string(path).unwrap();
    assert!(text.contains(from), "{text}");
    fs::write(path, text.replace(from, to)).unwrap();
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn rows<'a>(record: &'a Datum, tag: &str) -> &'a [(Symbol, Datum)] {
    match record {
        Datum::Node {
            tag: found, fields, ..
        } if found.as_qualified_str() == tag => fields,
        other => panic!("expected {tag}, got {other:?}"),
    }
}

fn text(fields: &[(Symbol, Datum)], name: &str) -> String {
    match fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
    {
        Some(Datum::String(value)) => value.clone(),
        other => panic!("missing {name}: {other:?}"),
    }
}

fn number(fields: &[(Symbol, Datum)], name: &str) -> u64 {
    match fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
    {
        Some(Datum::Number(value)) => value.canonical.parse().expect("count"),
        other => panic!("missing {name}: {other:?}"),
    }
}
