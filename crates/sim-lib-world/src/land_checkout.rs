// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checkout landing for one real git worktree.
//!
//! The foreign postimage comes from the published landing law. This module
//! writes that postimage into the worktree and does not create a git commit.
//! A second call writes nothing. An interrupt removes a partial file and
//! leaves the worktree bytes. Rollback writes a partial file and restores
//! the original bytes. A symlink is not followed, including a symlink root
//! written with a trailing slash. A hard-linked partial file is not truncated.

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

use super::drive;

const BASE: &[u8] = b"a\nb\nc\n";
const FOREIGN: &[u8] = b"A\nb\nc\n";
const REL_FILE: &str = "src/a.txt";
const DIRT: &str = "dirt.txt";
const GENERATED: &str = "generated/out.txt";
const PARTIAL: &str = "src/.land-partial";
// Linux O_NOFOLLOW. Opening a symlink at the final component returns ELOOP.
const OPEN_NOFOLLOW: i32 = 0o400_000;
const ELOOP: i32 = 40;
const MARKERS: &[&str] = &[
    "bo-private",
    "docs/private",
    "private-material:",
    "sim-private/",
];

struct Observed {
    root: PathBuf,
    head: String,
    dirt: Option<Vec<u8>>,
    generated: Option<Vec<u8>>,
    current: Vec<u8>,
}

enum Stop {
    Landed,
    Already,
    Absent,
    Interrupted,
    RolledBack,
    Escape,
    Alias,
    Leak,
    Bound,
}

/// Lands the foreign specimen in `root` or returns a checkout gap.
///
/// # Errors
/// Returns an error when the record cannot be represented.
pub(super) fn perform(root: &str) -> Result<Datum, WorldError> {
    let postimage = match drive::foreign_postimage() {
        Ok(bytes) => bytes,
        Err(_) => return gap("", "bound", "", 0),
    };
    match observe(Path::new(root)) {
        Ok(seen) => apply(&seen, &postimage),
        Err(Stop::Escape) => gap("", "symlink-escape", "", 0),
        Err(Stop::Leak) => gap("", "private-leakage", "", 0),
        Err(_) => gap("", "bound", "", 0),
    }
}

fn apply(seen: &Observed, postimage: &[u8]) -> Result<Datum, WorldError> {
    let root = &seen.root;
    let outcome = if marker(root, "interrupt") {
        clear_partial(root);
        Stop::Interrupted
    } else if marker(root, "rollback") {
        rollback(root, &seen.current)
    } else if seen.current == postimage {
        Stop::Already
    } else if seen.current == BASE {
        Stop::Absent
    } else if seen.current == FOREIGN {
        match write_postimage(root, postimage) {
            Ok(()) => Stop::Landed,
            Err(stop) => stop,
        }
    } else {
        Stop::Bound
    };
    if head_of(root).as_deref() != Some(seen.head.as_str()) {
        return gap(&seen.head, "bound", &seen.head, 0);
    }
    if !unchanged(root, DIRT, &seen.dirt) || !unchanged(root, GENERATED, &seen.generated) {
        return gap(&seen.head, "bound", &seen.head, 0);
    }
    let writes = u64::from(matches!(outcome, Stop::Landed));
    match outcome {
        Stop::Landed => success(seen, postimage, "landed", writes),
        Stop::Already => success(seen, postimage, "already-landed", writes),
        Stop::Absent => gap(&seen.head, "foreign-absent", &seen.head, writes),
        Stop::Interrupted => gap(&seen.head, "interrupted", &seen.head, writes),
        Stop::RolledBack => gap(&seen.head, "rolled-back", &seen.head, writes),
        Stop::Escape => gap(&seen.head, "symlink-escape", &seen.head, writes),
        Stop::Alias => gap(&seen.head, "hardlink-escape", &seen.head, writes),
        Stop::Leak => gap(&seen.head, "private-leakage", &seen.head, writes),
        Stop::Bound => gap(&seen.head, "bound", &seen.head, writes),
    }
}

fn observe(root: &Path) -> Result<Observed, Stop> {
    let root = real_dir(root)?;
    real_git(&root)?;
    let head = head_of(&root).ok_or(Stop::Bound)?;
    let committed = git(&root, &["show", "HEAD:src/a.txt"]).ok_or(Stop::Bound)?;
    if committed != BASE {
        return Err(Stop::Bound);
    }
    if leaked_file(&root, REL_FILE)? || leaked_file(&root, DIRT)? || leaked_file(&root, GENERATED)?
    {
        return Err(Stop::Leak);
    }
    let dirt = read_file(&root, DIRT)?;
    let generated = read_file(&root, GENERATED)?;
    let current = read_file(&root, REL_FILE)?.ok_or(Stop::Bound)?;
    Ok(Observed {
        root,
        head,
        dirt,
        generated,
        current,
    })
}

fn rollback(root: &Path, original: &[u8]) -> Stop {
    let partial = match contained(root, PARTIAL) {
        Ok(path) => path,
        Err(stop) => return stop,
    };
    if let Err(stop) = write_nofollow(&partial, original) {
        return stop;
    }
    clear_partial(root);
    match read_file(root, REL_FILE) {
        Ok(Some(bytes)) if bytes == original => Stop::RolledBack,
        _ => Stop::Bound,
    }
}

fn write_postimage(root: &Path, bytes: &[u8]) -> Result<(), Stop> {
    let path = contained(root, REL_FILE)?;
    let partial = contained(root, PARTIAL)?;
    write_nofollow(&partial, bytes)?;
    fs::rename(&partial, &path).map_err(|_| Stop::Bound)?;
    Ok(())
}

fn write_nofollow(path: &Path, bytes: &[u8]) -> Result<(), Stop> {
    if path
        .symlink_metadata()
        .is_ok_and(|meta| meta.file_type().is_symlink())
    {
        return Err(Stop::Escape);
    }
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .custom_flags(OPEN_NOFOLLOW)
        .open(path)
        .map_err(|error| {
            if error.raw_os_error() == Some(ELOOP) {
                Stop::Escape
            } else {
                Stop::Bound
            }
        })?;
    let meta = file.metadata().map_err(|_| Stop::Bound)?;
    if meta.file_type().is_symlink() {
        return Err(Stop::Escape);
    }
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(Stop::Alias);
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut prior = Vec::new();
    file.read_to_end(&mut prior).map_err(|_| Stop::Bound)?;
    file.set_len(0).map_err(|_| Stop::Bound)?;
    // Truncation leaves the offset at the old end. Seek before the plan bytes.
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    if file.write_all(bytes).is_err() {
        restore(&mut file, &prior);
        return Err(Stop::Bound);
    }
    let again = file.metadata().map_err(|_| Stop::Bound)?;
    if again.nlink() != 1 {
        restore(&mut file, &prior);
        return Err(Stop::Alias);
    }
    Ok(())
}

fn restore(file: &mut fs::File, prior: &[u8]) {
    if file.seek(SeekFrom::Start(0)).is_ok() {
        let _ = file.set_len(0);
        let _ = file.seek(SeekFrom::Start(0));
        let _ = file.write_all(prior);
    }
}

fn clear_partial(root: &Path) {
    if let Ok(path) = contained(root, PARTIAL) {
        let _ = fs::remove_file(path);
    }
}

fn unchanged(root: &Path, rel: &str, before: &Option<Vec<u8>>) -> bool {
    match (before, read_file(root, rel)) {
        (None, Ok(None)) => true,
        (Some(left), Ok(Some(right))) => left == &right,
        _ => false,
    }
}

fn real_dir(root: &Path) -> Result<PathBuf, Stop> {
    let probe = directory_probe(root);
    if probe.as_os_str().is_empty() {
        return Err(Stop::Bound);
    }
    let meta = fs::symlink_metadata(&probe).map_err(|_| Stop::Bound)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(Stop::Escape);
    }
    probe.canonicalize().map_err(|_| Stop::Bound)
}

/// Removes a trailing slash and a trailing `/.` before `lstat`.
///
/// Linux follows a symlink when the caller wrote `root/`. The probe keeps
/// every earlier component, including `..`, and does not follow the final name.
fn directory_probe(root: &Path) -> PathBuf {
    let mut bytes = root.as_os_str().as_bytes().to_vec();
    loop {
        if bytes.last() == Some(&b'/') {
            bytes.pop();
            continue;
        }
        if bytes.ends_with(b"/.") {
            bytes.truncate(bytes.len() - 2);
            continue;
        }
        break;
    }
    PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

fn real_git(root: &Path) -> Result<(), Stop> {
    let git = root.join(".git");
    let meta = fs::symlink_metadata(&git).map_err(|_| Stop::Bound)?;
    if !meta.file_type().is_dir() {
        return Err(Stop::Escape);
    }
    let canon = git.canonicalize().map_err(|_| Stop::Bound)?;
    if canon.starts_with(root) {
        Ok(())
    } else {
        Err(Stop::Escape)
    }
}

fn head_of(root: &Path) -> Option<String> {
    let bytes = git(root, &["rev-parse", "HEAD"])?;
    let text = String::from_utf8(bytes).ok()?;
    let head = text.trim();
    if head.len() == 40 || head.len() == 64 {
        Some(head.to_owned())
    } else {
        None
    }
}

fn git(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    if output.status.success() {
        Some(output.stdout)
    } else {
        None
    }
}

fn read_file(root: &Path, rel: &str) -> Result<Option<Vec<u8>>, Stop> {
    let Some(path) = located(root, rel)? else {
        return Ok(None);
    };
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(Stop::Escape),
        Ok(meta) if meta.is_file() => fs::read(&path).map(Some).map_err(|_| Stop::Bound),
        Ok(_) => Err(Stop::Bound),
        Err(_) => Ok(None),
    }
}

fn leaked_file(root: &Path, rel: &str) -> Result<bool, Stop> {
    match read_file(root, rel)? {
        Some(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Ok(MARKERS.iter().any(|marker| text.contains(marker))),
            Err(_) => Ok(false),
        },
        None => Ok(false),
    }
}

fn contained(root: &Path, rel: &str) -> Result<PathBuf, Stop> {
    located(root, rel)?.ok_or(Stop::Bound)
}

fn located(root: &Path, rel: &str) -> Result<Option<PathBuf>, Stop> {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return Err(Stop::Escape);
    }
    let mut path = root.to_path_buf();
    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        let last = index + 1 == parts.len();
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => return Err(Stop::Escape),
            Ok(meta) if !last && !meta.is_dir() => return Err(Stop::Bound),
            Ok(_) => {}
            Err(_) if last => return Ok(Some(path)),
            Err(_) => return Ok(None),
        }
    }
    let parent = path.parent().ok_or(Stop::Escape)?;
    let canon = parent.canonicalize().map_err(|_| Stop::Bound)?;
    if canon.starts_with(root) {
        Ok(Some(path))
    } else {
        Err(Stop::Escape)
    }
}

fn marker(root: &Path, name: &str) -> bool {
    fs::symlink_metadata(root.join(name))
        .map(|meta| meta.is_file())
        .unwrap_or(false)
}

fn success(
    seen: &Observed,
    postimage: &[u8],
    reason: &str,
    writes: u64,
) -> Result<Datum, WorldError> {
    node(
        "land-checkout-v1",
        vec![
            ("case", text("checkout")),
            ("dirt-sha256", text(&digest(seen.dirt.as_deref()))),
            ("disclosure", text("public")),
            ("generated-sha256", text(&digest(seen.generated.as_deref()))),
            ("git-commit", text("absent")),
            ("head", text(&seen.head)),
            ("postimage-sha256", text(&digest(Some(postimage)))),
            ("reason", text(reason)),
            ("writes", query::count_datum(writes)),
        ],
    )
}

fn gap(head: &str, reason: &str, evidence: &str, writes: u64) -> Result<Datum, WorldError> {
    node(
        "land-checkout-gap-v1",
        vec![
            ("case", text("checkout")),
            ("evidence", text(evidence)),
            ("head", text(head)),
            ("reason", text(reason)),
            ("writes", query::count_datum(writes)),
        ],
    )
}

fn node(tag: &str, fields: Vec<(&str, Datum)>) -> Result<Datum, WorldError> {
    Ok(Datum::Node {
        tag: Symbol::qualified("world", tag),
        fields: fields
            .into_iter()
            .map(|(name, value)| (Symbol::new(name), value))
            .collect(),
    })
}

fn text(value: &str) -> Datum {
    Datum::String(value.to_owned())
}

#[cfg(test)]
#[path = "land_checkout_tests.rs"]
mod tests;

fn digest(bytes: Option<&[u8]>) -> String {
    let Some(bytes) = bytes else {
        return String::new();
    };
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}
