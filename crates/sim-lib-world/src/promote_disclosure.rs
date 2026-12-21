// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Disclosure decision for one outward promote.
//!
//! A confirmed update is one effect and keeps its attempt until the
//! start file is recorded. A confirmed refusal writes nothing. A lost
//! status keeps its attempt and authorizes no later update or start.
//! Admitted inputs are read again immediately before the update.
//! Completion and those inputs are read once more while this attempt
//! is held, and only that attempt is removed.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::query;

const OBJECT_LIMIT: usize = 32 * 1024 * 1024;
const TEXT_LIMIT: usize = 1024 * 1024;

#[path = "promote_disclosure_git.rs"]
mod git_scan;

#[path = "promote_disclosure_attempt.rs"]
mod attempt;

#[path = "promote_disclosure_admit.rs"]
mod admit;

pub(super) fn decide(root: &str) -> Datum {
    let path = Path::new(root);
    let Ok(meta) = fs::symlink_metadata(path) else {
        return gap("missing-binding");
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return gap("missing-binding");
    }
    let Ok(root) = fs::canonicalize(path) else {
        return gap("missing-binding");
    };
    if fs::symlink_metadata(root.join("started")).is_ok() {
        return gap("unchecked-disclosure");
    }
    if attempt::held(&root) {
        return unresolved("unresolved-disclosure");
    }
    match assess(&root) {
        Ok(binding) => {
            if fs::symlink_metadata(root.join("started")).is_ok() {
                return gap("unchecked-disclosure");
            }
            if attempt::held(&root) {
                return unresolved("unresolved-disclosure");
            }
            fire_after_observation();
            if let Err(reason) = git_scan::match_remote(&root, &binding) {
                return gap(reason);
            }
            fire_before_update();
            if let Err(reason) = admit::still_admitted(&root, &binding) {
                return gap(reason);
            }
            match git_scan::update_remote(&root, &binding) {
                git_scan::RemoteWrite::Skipped => finish(&root, false, None),
                git_scan::RemoteWrite::Landed => {
                    let Some(admitted) = binding.expect.as_deref() else {
                        return moved("unchecked-disclosure");
                    };
                    finish(
                        &root,
                        true,
                        Some((
                            binding.destination.as_str(),
                            admitted,
                            binding.candidate.as_str(),
                        )),
                    )
                }
                git_scan::RemoteWrite::Absent(reason) => gap(reason),
                git_scan::RemoteWrite::Unresolved(reason) => unresolved(reason),
            }
        }
        Err(reason) => gap(reason),
    }
}

fn assess(root: &Path) -> Result<Binding, &'static str> {
    let binding = load_binding(root)?;
    let observed = load_observed(root)?;
    compare(&binding, &observed)?;
    require_evidence(&binding, &observed)?;
    let repo = repo_dir(root)?;
    git_scan::match_git(&repo, &binding)?;
    git_scan::match_remote(root, &binding)?;
    git_scan::history_clear(&repo, &binding)?;
    git_scan::package_clear(&observed.package, &binding)?;
    Ok(binding)
}

struct Binding {
    destination: String,
    base: String,
    candidate: String,
    bytes: String,
    grant: String,
    validation: String,
    review: String,
    audit: String,
    tokens: Vec<String>,
    digests: Vec<String>,
    blobs: Vec<String>,
    remote: Option<String>,
    expect: Option<String>,
}

struct Observed {
    destination: String,
    base: String,
    candidate: String,
    grant: String,
    validation: String,
    audit: String,
    review: String,
    package: Vec<u8>,
}

fn load_binding(root: &Path) -> Result<Binding, &'static str> {
    let text = read_text(&root.join("binding"))?;
    let mut destination = None;
    let mut base = None;
    let mut candidate = None;
    let mut bytes = None;
    let mut grant = None;
    let mut validation = None;
    let mut review = None;
    let mut audit = None;
    let mut tokens = Vec::new();
    let mut digests = Vec::new();
    let mut blobs = Vec::new();
    let mut remote = None;
    let mut expect = None;
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(' ') else {
            return Err("missing-binding");
        };
        if value.is_empty() {
            return Err("missing-binding");
        }
        match key {
            "destination" => assign(&mut destination, value)?,
            "base" => assign_hex(&mut base, value, 40)?,
            "candidate" => assign_hex(&mut candidate, value, 40)?,
            "bytes" => assign_hex(&mut bytes, value, 64)?,
            "grant" => assign(&mut grant, value)?,
            "validation" => assign(&mut validation, value)?,
            "review" => assign(&mut review, value)?,
            "audit" => assign(&mut audit, value)?,
            "forbidden" => tokens.push(value.to_owned()),
            "forbidden-sha256" => push_hex(&mut digests, value, 64)?,
            "forbidden-blob" => push_hex(&mut blobs, value, 40)?,
            "remote" => assign(&mut remote, value)?,
            "expect" => assign_hex(&mut expect, value, 40)?,
            _ => return Err("missing-binding"),
        }
    }
    match (&remote, &expect) {
        (None, None) => {}
        (Some(name), Some(_)) if remote_ok(name) => {}
        _ => return Err("missing-binding"),
    }
    if tokens.is_empty() && digests.is_empty() && blobs.is_empty() {
        return Err("missing-binding");
    }
    let destination = destination.ok_or("missing-binding")?;
    if !ref_ok(&destination) {
        return Err("missing-binding");
    }
    Ok(Binding {
        destination,
        base: base.ok_or("missing-binding")?,
        candidate: candidate.ok_or("missing-binding")?,
        bytes: bytes.ok_or("missing-binding")?,
        grant: grant.ok_or("missing-binding")?,
        validation: validation.ok_or("missing-binding")?,
        review: review.ok_or("missing-binding")?,
        audit: audit.ok_or("missing-binding")?,
        tokens,
        digests,
        blobs,
        remote,
        expect,
    })
}

fn remote_ok(remote: &str) -> bool {
    !remote.is_empty()
        && remote.len() <= 4096
        && !remote.starts_with('-')
        && !remote.starts_with([' ', '\t'])
        && !remote.contains(['\n', '\r', '\0', '\t'])
}

fn assign(slot: &mut Option<String>, value: &str) -> Result<(), &'static str> {
    if slot.is_some() {
        return Err("missing-binding");
    }
    *slot = Some(value.to_owned());
    Ok(())
}

fn assign_hex(slot: &mut Option<String>, value: &str, len: usize) -> Result<(), &'static str> {
    if slot.is_some() || !is_hex(value, len) {
        return Err("missing-binding");
    }
    *slot = Some(value.to_ascii_lowercase());
    Ok(())
}

fn push_hex(out: &mut Vec<String>, value: &str, len: usize) -> Result<(), &'static str> {
    if !is_hex(value, len) {
        return Err("missing-binding");
    }
    out.push(value.to_ascii_lowercase());
    Ok(())
}

fn load_observed(root: &Path) -> Result<Observed, &'static str> {
    let dir = root.join("observed");
    Ok(Observed {
        destination: read_text(&dir.join("destination"))?,
        base: read_text(&dir.join("base"))?,
        candidate: read_text(&dir.join("candidate"))?,
        grant: read_text(&dir.join("grant"))?,
        validation: read_text(&dir.join("validation"))?,
        audit: read_text(&dir.join("audit"))?,
        review: read_review(&dir.join("review"))?,
        package: read_bytes(&dir.join("package"), OBJECT_LIMIT)?,
    })
}

fn compare(binding: &Binding, observed: &Observed) -> Result<(), &'static str> {
    if observed.destination != binding.destination {
        return Err("changed-destination");
    }
    if observed.base != binding.base {
        return Err("changed-base");
    }
    if observed.candidate != binding.candidate {
        return Err("changed-head");
    }
    if sha256(&observed.package) != binding.bytes {
        return Err("changed-archive");
    }
    if observed.grant != binding.grant {
        return Err("changed-grant");
    }
    if observed.validation != binding.validation {
        return Err("unchecked-validation");
    }
    Ok(())
}

fn require_evidence(binding: &Binding, observed: &Observed) -> Result<(), &'static str> {
    if binding.validation != "VALIDATE_EXIT:0" {
        return Err("unchecked-validation");
    }
    let verdict = last_line(&observed.review);
    if verdict != "VERDICT: ACCEPT" {
        return Err("rejected-review");
    }
    if binding.review != verdict {
        return Err("stale-review");
    }
    if observed.audit != binding.audit {
        return Err("unchecked-audit");
    }
    if binding.audit != "AUDIT_PASS" {
        return Err("unchecked-audit");
    }
    Ok(())
}

fn last_line(text: &str) -> &str {
    text.lines()
        .rev()
        .find(|line| !line.is_empty())
        .unwrap_or("")
}

fn repo_dir(root: &Path) -> Result<PathBuf, &'static str> {
    let path = root.join("observed").join("repo");
    let meta = fs::symlink_metadata(&path).map_err(|_| "missing-binding")?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("missing-binding");
    }
    let canonical = fs::canonicalize(&path).map_err(|_| "unchecked-disclosure")?;
    if !canonical.starts_with(root) {
        return Err("unchecked-disclosure");
    }
    Ok(canonical)
}

impl Binding {
    fn exposed(&self, oid: &str, body: &[u8]) -> bool {
        if self.tokens.iter().any(|token| token.is_empty()) {
            return true;
        }
        if !oid.is_empty() && self.blobs.iter().any(|blob| blob == oid) {
            return true;
        }
        let digest = sha256(body);
        if self.digests.iter().any(|item| item == &digest) {
            return true;
        }
        self.tokens
            .iter()
            .any(|token| contains(body, token.as_bytes()))
    }
}

fn read_text(path: &Path) -> Result<String, &'static str> {
    let bytes = read_bytes(path, TEXT_LIMIT)?;
    let text = String::from_utf8(bytes).map_err(|_| "missing-binding")?;
    Ok(text.trim_end_matches(['\n', '\r']).to_owned())
}

fn read_review(path: &Path) -> Result<String, &'static str> {
    let bytes = read_bytes(path, TEXT_LIMIT)?;
    String::from_utf8(bytes).map_err(|_| "missing-binding")
}

fn read_bytes(path: &Path, limit: usize) -> Result<Vec<u8>, &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "missing-binding")?;
    if !meta.file_type().is_file() {
        return Err("missing-binding");
    }
    let len = usize::try_from(meta.len()).map_err(|_| "unchecked-disclosure")?;
    if len > limit {
        return Err("unchecked-disclosure");
    }
    let bytes = fs::read(path).map_err(|_| "unchecked-disclosure")?;
    if bytes.len() > limit {
        return Err("unchecked-disclosure");
    }
    Ok(bytes)
}

fn write_start(path: &Path) -> bool {
    #[cfg(test)]
    if FAIL_START.with(|slot| slot.replace(false)) {
        return false;
    }
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    if file.write_all(b"started\n").is_err() {
        drop(file);
        let _ = fs::remove_file(path);
        return false;
    }
    true
}

fn sha256(bytes: &[u8]) -> String {
    hex_bytes(&Sha256::digest(bytes))
}

fn hex_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && hay.windows(needle.len()).any(|window| window == needle)
}

fn is_hex(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn ref_ok(name: &str) -> bool {
    name.starts_with("refs/")
        && !name.contains("//")
        && !name.contains("..")
        && !name.ends_with('/')
        && name.len() <= 256
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '.' | '-'))
}

fn finish(root: &Path, wrote: bool, owned: Option<(&str, &str, &str)>) -> Datum {
    if write_start(&root.join("started")) {
        if let Some((destination, admitted, candidate)) = owned {
            attempt::release_matching(root, destination, admitted, candidate);
        }
        allowed()
    } else if wrote {
        moved("unchecked-disclosure")
    } else {
        gap("unchecked-disclosure")
    }
}

/// Reads completion and the original admission while `attempt` is held.
///
/// The history scan runs after admission has already been read. A start
/// file or a grant that no longer matches that admission does not dispatch.
fn owned_before_dispatch(root: &Path, binding: &Binding) -> Result<(), &'static str> {
    let repo = repo_dir(root)?;
    git_scan::history_while_held(&repo, binding)?;
    if fs::symlink_metadata(root.join("started")).is_ok() {
        return Err("unchecked-disclosure");
    }
    admit::reread_admission(root, binding)
}

fn report(tag: &str, effects: Option<u64>, reason: Option<&str>, starts: u64) -> Datum {
    let mut fields = Vec::new();
    if let Some(effects) = effects {
        fields.push((Symbol::new("effects"), query::count_datum(effects)));
    }
    if let Some(reason) = reason {
        fields.push((Symbol::new("reason"), Datum::String(reason.to_owned())));
    }
    fields.push((Symbol::new("resident"), Datum::Bool(true)));
    fields.push((Symbol::new("starts"), query::count_datum(starts)));
    fields.push((Symbol::new("subprocesses"), query::count_datum(0)));
    Datum::Node {
        tag: Symbol::qualified("world", tag),
        fields,
    }
}

fn allowed() -> Datum {
    report("promote-disclose-v1", Some(1), None, 1)
}

fn gap(reason: &'static str) -> Datum {
    report("promote-disclose-gap-v1", Some(0), Some(reason), 0)
}

fn moved(reason: &'static str) -> Datum {
    report("promote-disclose-gap-v1", Some(1), Some(reason), 0)
}

fn unresolved(reason: &'static str) -> Datum {
    report("promote-disclose-gap-v1", None, Some(reason), 0)
}

#[cfg(test)]
std::thread_local! {
    static AFTER_OBSERVATION: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn arm_after_observation(hook: fn()) {
    AFTER_OBSERVATION.with(|slot| slot.set(Some(hook)));
}

#[cfg(test)]
fn clear_after_observation() {
    AFTER_OBSERVATION.with(|slot| slot.set(None));
}

fn fire_after_observation() {
    #[cfg(test)]
    {
        let hook = AFTER_OBSERVATION.with(|slot| slot.take());
        if let Some(hook) = hook {
            hook();
        }
    }
}

#[cfg(test)]
std::thread_local! {
    static BEFORE_UPDATE: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

/// Arms one hook that runs after the last remote read.
#[cfg(test)]
fn arm_before_update(hook: fn()) {
    BEFORE_UPDATE.with(|slot| slot.set(Some(hook)));
}

/// Drops an update hook that disclosure did not take.
#[cfg(test)]
fn clear_before_update() {
    BEFORE_UPDATE.with(|slot| slot.set(None));
}

fn fire_before_update() {
    #[cfg(test)]
    {
        let hook = BEFORE_UPDATE.with(|slot| slot.take());
        if let Some(hook) = hook {
            hook();
        }
    }
}

#[cfg(test)]
std::thread_local! {
    static DURING_HISTORY: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

/// Arms one hook that runs during the history scan held with the attempt.
#[cfg(test)]
fn arm_during_history(hook: fn()) {
    DURING_HISTORY.with(|slot| slot.set(Some(hook)));
}

/// Drops a history hook that disclosure did not take.
#[cfg(test)]
fn clear_during_history() {
    DURING_HISTORY.with(|slot| slot.set(None));
}

fn fire_during_history() {
    #[cfg(test)]
    {
        let hook = DURING_HISTORY.with(|slot| slot.take());
        if let Some(hook) = hook {
            hook();
        }
    }
}

#[cfg(test)]
std::thread_local! {
    static FAIL_START: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Arms one missing start file after a landed update.
#[cfg(test)]
fn arm_fail_start() {
    FAIL_START.with(|slot| slot.set(true));
}

/// Drops a start failure that disclosure did not take.
#[cfg(test)]
fn clear_fail_start() {
    FAIL_START.with(|slot| slot.set(false));
}

#[cfg(test)]
#[path = "promote_disclosure_tests.rs"]
mod tests;
