// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Artifact postimage taken from the land command's second file read.
//!
//! The land command opens the checkout file again and stores that hash
//! in the native directory. The stored occurrence is the succession text
//! the land append wrote. Completion returns that row when the live log
//! hashes to the selected occurrence and the stored occurrence is still a
//! newline-terminated prefix of that log. A later append on the same log
//! keeps the row. A different log does not. Two agreeing reads of one
//! owner are one artifact. Disagreeing reads of one owner are omitted.
//! A completion document that repeats the hash strings did not perform
//! the open, so that list stays empty.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use sim_kernel::Datum;

use super::ArtifactPostimage;

const STORE: &str = "land-reads";
const HEADER: &str = "land-read-v2";
const LIMIT: u64 = 65_536;

/// Submitted land rows do not supply an artifact.
///
/// Equal `observed-sha256` and `postimage-sha256` strings are the
/// document repeating itself. They are not the land command's second open.
pub(crate) fn land_artifacts(bundle: &Datum) -> Vec<ArtifactPostimage> {
    let _submitted = bundle;
    Vec::new()
}

/// Remembers one second read against the succession text `written`.
///
/// `written` is the log the land append just published. Reading the file
/// again would bind the row to whatever the log says at that later moment.
pub(crate) fn retain_land_read(owner: &str, postimage: &str, written: Option<&str>) {
    let Some(log) = written else {
        return;
    };
    if !is_head(owner) || !is_hex(postimage, 64) {
        return;
    }
    let Some(root) = crate::stage_one::observation_root() else {
        return;
    };
    if !crate::converge::native_store::ensure_private_root(&root) {
        return;
    }
    let path = root.join(STORE);
    if path_is_unsafe(&path) {
        return;
    }
    let occurrence = crate::succeed::occurrence_of(log);
    if !is_hex(&occurrence, 64) {
        return;
    }
    let mut rows = read_rows(&path);
    if let Some(found) = rows
        .iter_mut()
        .find(|(seen, head, _)| seen == &occurrence && head == owner)
    {
        found.2 = postimage.to_owned();
    } else {
        rows.push((occurrence, owner.to_owned(), postimage.to_owned()));
    }
    let _ = write_rows(&path, &rows);
}

/// Artifacts the land command stored for the succession that is `occurrence`.
pub(crate) fn artifacts_for_occurrence(occurrence: &str) -> Vec<ArtifactPostimage> {
    if !is_hex(occurrence, 64) {
        return Vec::new();
    }
    let Some(log) = crate::stage_one::read_succession() else {
        return Vec::new();
    };
    if crate::succeed::occurrence_of(&log) != occurrence {
        return Vec::new();
    }
    let Some(root) = crate::stage_one::observation_root() else {
        return Vec::new();
    };
    let mut chosen: BTreeMap<String, String> = BTreeMap::new();
    let mut blocked = BTreeSet::new();
    for (seen, owner, postimage) in read_rows(&root.join(STORE)) {
        if !prefix_occurrence(&log, &seen) || blocked.contains(&owner) {
            continue;
        }
        if let Some(prior) = chosen.get(&owner) {
            if prior != &postimage {
                chosen.remove(&owner);
                blocked.insert(owner);
            }
            continue;
        }
        chosen.insert(owner, postimage);
    }
    chosen
        .into_iter()
        .map(|(owner, postimage)| ArtifactPostimage { owner, postimage })
        .collect()
}

fn prefix_occurrence(log: &str, stored: &str) -> bool {
    let bytes = log.as_bytes();
    let mut end = 0;
    while end < bytes.len() {
        let Some(rel) = bytes[end..].iter().position(|byte| *byte == b'\n') else {
            return false;
        };
        end += rel + 1;
        if crate::succeed::occurrence_of(&log[..end]) == stored {
            return true;
        }
    }
    false
}

fn read_rows(path: &Path) -> Vec<(String, String, String)> {
    let Some(text) = read_store(path) else {
        return Vec::new();
    };
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Vec::new();
    }
    let mut rows = Vec::new();
    for line in lines {
        let mut parts = line.split(' ');
        let Some(occurrence) = parts.next() else {
            return Vec::new();
        };
        let Some(owner) = parts.next() else {
            return Vec::new();
        };
        let Some(postimage) = parts.next() else {
            return Vec::new();
        };
        if parts.next().is_some()
            || !is_hex(occurrence, 64)
            || !is_head(owner)
            || !is_hex(postimage, 64)
        {
            return Vec::new();
        }
        rows.push((
            occurrence.to_owned(),
            owner.to_owned(),
            postimage.to_owned(),
        ));
    }
    rows
}

fn read_store(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.permissions().mode() & 0o077 != 0 || meta.len() > LIMIT {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    (u64::try_from(text.len()).unwrap_or(u64::MAX) <= LIMIT).then_some(text)
}

fn write_rows(path: &Path, rows: &[(String, String, String)]) -> bool {
    let mut body = String::from(HEADER);
    body.push('\n');
    for (occurrence, owner, postimage) in rows {
        body.push_str(occurrence);
        body.push(' ');
        body.push_str(owner);
        body.push(' ');
        body.push_str(postimage);
        body.push('\n');
    }
    if u64::try_from(body.len()).unwrap_or(u64::MAX) > LIMIT {
        return false;
    }
    let temp = path.with_file_name(format!(".{STORE}-{}.tmp", std::process::id()));
    let mut file = match OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)
    {
        Ok(file) => file,
        Err(_) => return false,
    };
    if file.write_all(body.as_bytes()).is_err() || file.sync_all().is_err() {
        let _ = fs::remove_file(&temp);
        return false;
    }
    if fs::rename(&temp, path).is_err() {
        let _ = fs::remove_file(&temp);
        return false;
    }
    true
}

fn path_is_unsafe(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => !meta.file_type().is_file(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

pub(crate) fn is_head(text: &str) -> bool {
    is_hex(text, 40) || is_hex(text, 64)
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use sim_kernel::Symbol;

    use super::*;

    const HASH: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
    const OTHER: &str = "a38b4b687a3fe7577f2b684859c250bf8862e3580fd43e8df2ee97b49a4f0cb6";

    fn row(head: &str, observed: Option<&str>, postimage: &str) -> Datum {
        let mut fields = vec![
            (Symbol::new("head"), Datum::String(head.to_owned())),
            (
                Symbol::new("postimage-sha256"),
                Datum::String(postimage.to_owned()),
            ),
        ];
        if let Some(observed) = observed {
            fields.push((
                Symbol::new("observed-sha256"),
                Datum::String(observed.to_owned()),
            ));
        }
        Datum::Node {
            tag: Symbol::qualified("world", "land-checkout-v1"),
            fields,
        }
    }

    fn bundle(rows: Vec<Datum>) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(Symbol::new("land"), Datum::Vector(rows))],
        }
    }

    #[test]
    fn a_custody_hash_alone_supplies_no_artifact() {
        let fresh = bundle(vec![row("head", None, HASH), row("head", None, HASH)]);
        assert!(land_artifacts(&fresh).is_empty());
    }

    #[test]
    fn copied_hashes_supply_no_artifact() {
        let fresh = bundle(vec![
            row("abc", Some(HASH), HASH),
            row("abc", Some(HASH), HASH),
        ]);
        assert!(
            land_artifacts(&fresh).is_empty(),
            "copied hashes became an artifact"
        );
    }

    #[test]
    fn a_mismatch_or_a_single_row_supplies_nothing() {
        let split = bundle(vec![
            row("abc", Some(HASH), HASH),
            row("abc", Some(OTHER), OTHER),
        ]);
        assert!(land_artifacts(&split).is_empty());
        let copied = bundle(vec![
            row("abc", Some(HASH), OTHER),
            row("abc", Some(HASH), OTHER),
        ]);
        assert!(land_artifacts(&copied).is_empty());
        let one = bundle(vec![row("abc", Some(HASH), HASH)]);
        assert!(land_artifacts(&one).is_empty());
    }
}
