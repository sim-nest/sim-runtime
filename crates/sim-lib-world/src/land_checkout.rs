// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checkout landing for one real git worktree.
//!
//! The foreign postimage comes from the published landing law. This module
//! writes that postimage into the worktree and does not create a git commit.
//! A second call writes nothing. An interrupt leaves a partial name and the
//! worktree bytes in place. Rollback leaves a partial name and the original
//! bytes in place. A symlink is not followed, including a symlink root
//! written with a trailing slash or a symlink at `src`. Writes use the opened
//! source directory. A hard link is classified before its bytes are scanned,
//! including when those bytes carry a private marker or when another name
//! shares that inode. An existing partial is classified and left in place.
//! Publication copies the held unnamed inode through a descriptor for the
//! pinned target. An inode that already has a link is not published. A hard
//! link that appears after observation stays a hard-link escape, including
//! when the target already holds the postimage. A private edit before the
//! store is left in place. A descriptor this process still holds for that
//! inode blocks the store. A missing descriptor listing, or an unreadable
//! flag word for a descriptor of this process, returns bound and does not
//! write. A failed publication restores the prior bytes. A stat failure after
//! the write returns that restore result. When the pinned inode has no
//! remaining directory link, the name that stands there is classified and
//! left in place: private bytes are leakage, and any other replacement is
//! bound. The same classification applies when that link count reaches zero
//! while the store descriptor is open, and when the count is zero after the
//! write. A name that no longer refers to that descriptor is classified the
//! same way, including when the old inode remains linked under another name.
//! The store stats `a.txt` and compares it with the pin before any
//! read-write open. A mismatch is classified and that name is not opened.
//! The open uses nonblocking mode. A cached postimage is not treated as
//! already landed when the name no longer refers to the pin. A worktree
//! read stats each component before it opens the final file, and it skips
//! an identity that was already classified. The last name check is
//! immediately before the byte write. A name-check error after the write
//! restores the prior bytes. A rename during the write can still expose
//! the plan through the old inode until that check restores it. The
//! advisory lock is not a compare-and-swap. The holder scan does not see
//! another process.
//! An identity lookup that fails for a
//! reason other than a missing descriptor number returns bound and does not
//! write. A missing number is closed. A read beneath the worktree rejects a
//! symlink at every component.

use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

use super::drive;

#[path = "land_checkout_fd.rs"]
mod fd;

const BASE: &[u8] = b"a\nb\nc\n";
const FOREIGN: &[u8] = b"A\nb\nc\n";
const DIRT: &str = "dirt.txt";
const GENERATED: &str = "generated/out.txt";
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
    pin: Option<std::fs::File>,
    alias: bool,
    src: fd::Src,
    tree: fd::Root,
}

#[derive(Debug)]
enum Stop {
    Landed,
    Already,
    Absent,
    Interrupted,
    RolledBack,
    Escape,
    Alias,
    Leak,
    Unlinked,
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
        Err(Stop::Alias) => gap("", "hardlink-escape", "", 0),
        Err(Stop::Leak) => gap("", "private-leakage", "", 0),
        Err(_) => gap("", "bound", "", 0),
    }
}

fn apply(seen: &Observed, postimage: &[u8]) -> Result<Datum, WorldError> {
    let root = &seen.root;
    fd::fire(root, fd::Interval::BeforeApply);
    if let Some(pin) = seen.pin.as_ref() {
        match fd::class_pin(pin) {
            Ok(fd::PinClass::Aliased) => {
                if head_of(root).as_deref() != Some(seen.head.as_str()) {
                    return gap(&seen.head, "bound", &seen.head, 0);
                }
                return gap(&seen.head, "hardlink-escape", &seen.head, 0);
            }
            Ok(fd::PinClass::Single) => match fd::names_pin(&seen.src, pin) {
                Ok(true) => {}
                Ok(false) => return replaced_name(seen),
                Err(_) => return gap(&seen.head, "bound", &seen.head, 0),
            },
            Ok(fd::PinClass::Unlinked) => return replaced_name(seen),
            Err(_) => return gap(&seen.head, "bound", &seen.head, 0),
        }
    }
    if seen.alias {
        if head_of(root).as_deref() != Some(seen.head.as_str()) {
            return gap(&seen.head, "bound", &seen.head, 0);
        }
        return gap(&seen.head, "hardlink-escape", &seen.head, 0);
    }
    let outcome = if marker(root, "interrupt") {
        match clear_partial(&seen.src) {
            Ok(()) => Stop::Interrupted,
            Err(stop) => stop,
        }
    } else if marker(root, "rollback") {
        rollback(&seen.src, &seen.current)
    } else if seen.current == postimage {
        Stop::Already
    } else if seen.current == BASE {
        Stop::Absent
    } else if seen.current == FOREIGN {
        match seen.pin.as_ref() {
            Some(pin) => match write_postimage(&seen.src, postimage, pin, &seen.current, root) {
                Ok(()) => Stop::Landed,
                Err(stop) => stop,
            },
            None => Stop::Bound,
        }
    } else {
        Stop::Bound
    };
    if matches!(outcome, Stop::Alias | Stop::Escape | Stop::Leak) {
        return report(seen, postimage, outcome);
    }
    if head_of(root).as_deref() != Some(seen.head.as_str()) {
        return gap(&seen.head, "bound", &seen.head, 0);
    }
    if !unchanged(&seen.tree, DIRT, &seen.dirt)
        || !unchanged(&seen.tree, GENERATED, &seen.generated)
    {
        return gap(&seen.head, "bound", &seen.head, 0);
    }
    report(seen, postimage, outcome)
}

/// The pinned inode has no directory name. Classify the name that stands
/// there now and leave that name in place.
fn replaced_name(seen: &Observed) -> Result<Datum, WorldError> {
    if head_of(&seen.root).as_deref() != Some(seen.head.as_str()) {
        return gap(&seen.head, "bound", &seen.head, 0);
    }
    match fd::class_target(&seen.src) {
        Ok(fd::Target::File { bytes, .. }) if private_bytes(&bytes) => {
            gap(&seen.head, "private-leakage", &seen.head, 0)
        }
        Ok(fd::Target::Alias(_)) => gap(&seen.head, "hardlink-escape", &seen.head, 0),
        Err(Stop::Escape) => gap(&seen.head, "symlink-escape", &seen.head, 0),
        Err(Stop::Alias) => gap(&seen.head, "hardlink-escape", &seen.head, 0),
        Err(Stop::Leak) => gap(&seen.head, "private-leakage", &seen.head, 0),
        _ => gap(&seen.head, "bound", &seen.head, 0),
    }
}

fn report(seen: &Observed, postimage: &[u8], outcome: Stop) -> Result<Datum, WorldError> {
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
        Stop::Unlinked => gap(&seen.head, "bound", &seen.head, writes),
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
    let tree = fd::open_root(&root)?;
    let (src, partial) = partial_hold(&root)?;
    let mut skip = Vec::new();
    if let Some(id) = partial {
        skip.push(id);
    }
    let (current, pin, target_alias) = match fd::class_target(&src)? {
        fd::Target::Alias(id) => {
            skip.push(id);
            (Vec::new(), None, true)
        }
        fd::Target::File { bytes, pin } => {
            if private_bytes(&bytes) {
                return Err(Stop::Leak);
            }
            (bytes, Some(pin), false)
        }
    };
    let dirt = fd::read_rel(&tree, DIRT, &skip)?;
    let generated = fd::read_rel(&tree, GENERATED, &skip)?;
    if private_rel(&dirt) || private_rel(&generated) {
        return Err(Stop::Leak);
    }
    Ok(Observed {
        root,
        head,
        dirt: snapshot(dirt),
        generated: snapshot(generated),
        current,
        pin,
        alias: partial.is_some() || target_alias,
        src,
        tree,
    })
}

fn partial_hold(root: &Path) -> Result<(fd::Src, Option<fd::Identity>), Stop> {
    let src = fd::open_src(root)?;
    let skip = match fd::class_partial(&src)? {
        fd::Class::Link => return Err(Stop::Escape),
        fd::Class::Alias(id) => Some(id),
        fd::Class::Absent => None,
        fd::Class::File(bytes) if private_bytes(&bytes) => return Err(Stop::Leak),
        fd::Class::File(_) => None,
    };
    Ok((src, skip))
}

fn rollback(src: &fd::Src, original: &[u8]) -> Stop {
    if let Err(stop) = fd::retain_existing(src) {
        return stop;
    }
    if fd::hold_closed(src, original).is_err() {
        return Stop::Bound;
    }
    match fd::read_name(src, "a.txt") {
        Ok(bytes) if bytes == original => Stop::RolledBack,
        Ok(bytes) if private_bytes(&bytes) => Stop::Leak,
        Err(Stop::Escape) => Stop::Escape,
        Err(Stop::Alias) => Stop::Alias,
        Err(Stop::Leak) => Stop::Leak,
        _ => Stop::Bound,
    }
}

fn write_postimage(
    src: &fd::Src,
    bytes: &[u8],
    pin: &std::fs::File,
    original: &[u8],
    root: &Path,
) -> Result<(), Stop> {
    let written = fd::write_partial(src, bytes)?;
    fd::publish(src, &written, pin, original, root)
}

fn clear_partial(src: &fd::Src) -> Result<(), Stop> {
    fd::retain_existing(src)
}

fn unchanged(tree: &fd::Root, rel: &str, before: &Option<Vec<u8>>) -> bool {
    match (before, fd::read_rel(tree, rel, &[])) {
        (None, Ok(fd::Rel::Missing)) => true,
        (Some(left), Ok(fd::Rel::Bytes(right))) => left == &right,
        _ => false,
    }
}

fn private_rel(rel: &fd::Rel) -> bool {
    match rel {
        fd::Rel::Bytes(bytes) => private_bytes(bytes),
        fd::Rel::Missing | fd::Rel::Skipped => false,
    }
}

fn snapshot(rel: fd::Rel) -> Option<Vec<u8>> {
    match rel {
        fd::Rel::Bytes(bytes) => Some(bytes),
        fd::Rel::Missing | fd::Rel::Skipped => None,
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

fn private_bytes(bytes: &[u8]) -> bool {
    MARKERS
        .iter()
        .any(|marker| contains_bytes(bytes, marker.as_bytes()))
}

fn contains_bytes(bytes: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && bytes.windows(needle.len()).any(|window| window == needle)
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
