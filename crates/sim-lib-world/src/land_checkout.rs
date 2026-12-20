// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Checkout landing for one real git worktree.
//!
//! The production caller is `sim world land checkout PATH`.
//! The postimage is written to an unnamed inode and installed with one
//! rename. That write does not modify the observed inode, including when
//! the process pauses after the lease check.
//! `sim world land provision PATH` creates
//! the protected parent and the checkout together and writes a seal naming
//! their device, inode, the creating owner, and the parent directory
//! timestamp. Admission accepts only that owner and creates nothing. A
//! missing seal, another owner, a parent that already existed, a changed
//! parent timestamp, a shared mode, a checkout the owner
//! cannot write, or a visible writable descriptor refuses the call before
//! the first mutation and leaves names, bytes, and permissions untouched.
//! The lock file is created with the checkout. An admitted call holds it
//! through the final read-back. The result hashes the bytes read back under that
//! hold, including a second call that writes nothing. It then opens `src/a.txt`
//! again and stores that hash as `observed-sha256`. A different byte is a gap.
//! The caller path is not
//! replaced by a canonical path. The call does not create a git commit. An
//! interrupt classifies a partial name and leaves the worktree bytes in
//! place. A symlink is not followed, including a symlink root written with a
//! trailing slash or a symlink at `src`. A hard link is classified before
//! its bytes are scanned, including when those bytes carry a private marker.
//! Private bytes are leakage and are left in place. A read beneath the
//! worktree rejects a symlink at every component.
//! The committed blob is read through a private git directory, so the
//! checkout configuration is not opened.

use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

use super::drive;

#[path = "land_checkout_custody.rs"]
mod custody;
#[path = "land_checkout_fd.rs"]
mod fd;
#[path = "land_checkout_git.rs"]
mod git_read;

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
    Absent,
    Interrupted,
    RolledBack,
    Escape,
    Alias,
    Leak,
    #[cfg_attr(not(test), allow(dead_code))]
    Unlinked,
    Bound,
    Custody,
}

/// Creates one protected checkout at `root`. The parent must not exist.
///
/// # Errors
/// Returns an error when the record cannot be represented.
pub(super) fn provision_record(root: &str) -> Result<Datum, WorldError> {
    match custody::provision(Path::new(root)) {
        Ok(()) => gap("", "provisioned", root, 0),
        Err(Stop::Escape) => gap("", "symlink-escape", "", 0),
        Err(Stop::Custody) => gap("", "custody-refused", "", 0),
        Err(_) => gap("", "bound", "", 0),
    }
}

#[cfg(test)]
fn provision(checkout: &Path) -> Result<(), Stop> {
    custody::provision(checkout)
}

/// Lands the foreign specimen in `root` or returns a checkout gap.
///
/// # Errors
/// Returns an error when the record cannot be represented.
pub(super) fn perform(root: &str) -> Result<Datum, WorldError> {
    perform_for(root, None)
}

/// Lands `root` and, when `change` is set, records that committed original.
///
/// An open succession admits the named id only when that succession's
/// project, selector, and observed edit authorize a performed postimage.
/// The named checkout writes that postimage. An omitted id still writes
/// the foreign postimage, and only when the succession authorizes it.
/// When that succession names a base head, the observed checkout head must
/// be the head captured with that edit. A later read of the succession does
/// not replace it. A different id, selector, edit, or an unreadable
/// succession returns before observation.
/// Omitting the id returns before observation when the succession is
/// unreadable or selected and does not authorize this postimage. A disputed
/// log, and a present log with no succession row, keep the omitted checkout
/// and return a named id before observation. With no succession file, the
/// admitted original is [`bound_change`] of this postimage.
///
/// # Errors
/// Returns an error when the record cannot be represented.
pub(super) fn perform_for(root: &str, change: Option<&str>) -> Result<Datum, WorldError> {
    let candidate = match drive::foreign_postimage() {
        Ok(bytes) => bytes,
        Err(_) => return gap("", "bound", "", 0),
    };
    let (expected, postimage) = match crate::completion::admit_intent(&candidate, change) {
        crate::completion::CheckoutIntent::Stop(reason) => return gap("", reason, "", 0),
        crate::completion::CheckoutIntent::Carry(carried) => {
            (carried.head, carried.postimage.unwrap_or(candidate))
        }
    };
    match observe(Path::new(root)) {
        Ok(mut seen) => {
            fd::fire(Path::new(root), fd::Interval::BeforeHead);
            if expected.as_deref().is_some_and(|head| head != seen.head) {
                return gap(&seen.head, "foreign-head", &seen.head, 0);
            }
            apply(&mut seen, &postimage, change)
        }
        Err(Stop::Escape) => gap("", "symlink-escape", "", 0),
        Err(Stop::Alias) => gap("", "hardlink-escape", "", 0),
        Err(Stop::Leak) => gap("", "private-leakage", "", 0),
        Err(Stop::Custody) => gap("", "custody-refused", "", 0),
        Err(_) => gap("", "bound", "", 0),
    }
}

fn apply(seen: &mut Observed, postimage: &[u8], change: Option<&str>) -> Result<Datum, WorldError> {
    let root_owned = seen.root.clone();
    let root = root_owned.as_path();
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
        match custody::admit(seen) {
            Ok(_hold) => match clear_partial(&seen.src) {
                Ok(()) => classify_interrupt(&seen.src),
                Err(stop) => stop,
            },
            Err(stop) => stop,
        }
    } else if marker(root, "rollback") {
        match custody::admit(seen) {
            Ok(_hold) => rollback(seen),
            Err(stop) => stop,
        }
    } else if seen.current == postimage || seen.current == FOREIGN {
        if seen.pin.is_none() {
            Stop::Bound
        } else {
            return match custody::publish(seen, postimage) {
                Ok(custody::Decision::Landed(read_back)) => {
                    success(seen, &read_back, "landed", 1, change)
                }
                Ok(custody::Decision::Already(read_back)) => {
                    success(seen, &read_back, "already-landed", 0, change)
                }
                Err(stop) => report(seen, stop),
            };
        }
    } else if seen.current == BASE {
        Stop::Absent
    } else {
        Stop::Bound
    };
    if matches!(outcome, Stop::Alias | Stop::Escape | Stop::Leak) {
        return report(seen, outcome);
    }
    if head_of(root).as_deref() != Some(seen.head.as_str()) {
        return gap(&seen.head, "bound", &seen.head, 0);
    }
    if !unchanged(&seen.tree, DIRT, &seen.dirt)
        || !unchanged(&seen.tree, GENERATED, &seen.generated)
    {
        return gap(&seen.head, "bound", &seen.head, 0);
    }
    report(seen, outcome)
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

fn report(seen: &Observed, outcome: Stop) -> Result<Datum, WorldError> {
    let writes = 0;
    match outcome {
        Stop::Absent => gap(&seen.head, "foreign-absent", &seen.head, writes),
        Stop::Interrupted => gap(&seen.head, "interrupted", &seen.head, writes),
        Stop::RolledBack => gap(&seen.head, "rolled-back", &seen.head, writes),
        Stop::Escape => gap(&seen.head, "symlink-escape", &seen.head, writes),
        Stop::Alias => gap(&seen.head, "hardlink-escape", &seen.head, writes),
        Stop::Leak => gap(&seen.head, "private-leakage", &seen.head, writes),
        Stop::Unlinked => gap(&seen.head, "bound", &seen.head, writes),
        Stop::Bound => gap(&seen.head, "bound", &seen.head, writes),
        Stop::Custody => gap(&seen.head, "custody-refused", &seen.head, writes),
    }
}

fn observe(root: &Path) -> Result<Observed, Stop> {
    let root = real_dir(root)?;
    custody::require_provisioned(&root)?;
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

fn rollback(seen: &mut Observed) -> Stop {
    if let Err(stop) = fd::retain_existing(&seen.src) {
        return stop;
    }
    if let Err(stop) = custody::stage_rollback(seen) {
        return stop;
    }
    match fd::read_name(&seen.src, "a.txt") {
        Ok(bytes) if bytes == seen.current => Stop::RolledBack,
        Ok(bytes) if private_bytes(&bytes) => Stop::Leak,
        Err(Stop::Escape) => Stop::Escape,
        Err(Stop::Alias) => Stop::Alias,
        Err(Stop::Leak) => Stop::Leak,
        _ => Stop::Bound,
    }
}

fn clear_partial(src: &fd::Src) -> Result<(), Stop> {
    fd::retain_existing(src)
}

fn classify_interrupt(src: &fd::Src) -> Stop {
    match fd::class_target(src) {
        Ok(fd::Target::File { bytes, .. }) if private_bytes(&bytes) => Stop::Leak,
        Ok(fd::Target::File { .. }) => Stop::Interrupted,
        Ok(fd::Target::Alias(_)) => Stop::Alias,
        Err(stop) => stop,
    }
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
    Ok(probe)
}

/// Removes a trailing slash and a trailing `/.` before `lstat`.
///
/// Linux follows a symlink when the caller writes `root/`. The probe keeps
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
    custody::git_directory(root)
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
    git_read::committed(root, args)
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
    change: Option<&str>,
) -> Result<Datum, WorldError> {
    let observed = match observe_file(seen, postimage) {
        Ok(bytes) => bytes,
        Err(reason) => return gap(&seen.head, reason, &seen.head, writes),
    };
    let observed_hash = digest(Some(&observed));
    let mut fields = vec![
        ("case", text("checkout")),
        ("dirt-sha256", text(&digest(seen.dirt.as_deref()))),
        ("disclosure", text("public")),
        ("generated-sha256", text(&digest(seen.generated.as_deref()))),
        ("git-commit", text("absent")),
        ("head", text(&seen.head)),
        ("observed-sha256", text(&observed_hash)),
        ("postimage-sha256", text(&digest(Some(postimage)))),
        ("reason", text(reason)),
        ("writes", query::count_datum(writes)),
    ];
    if let Some(id) = change {
        fields.push(("change", text(id)));
    }
    node("land-checkout-v1", fields)
}

fn observe_file(seen: &Observed, postimage: &[u8]) -> Result<Vec<u8>, &'static str> {
    fd::fire(&seen.root, fd::Interval::BeforeObserve);
    let bytes = match fd::read_rel(&seen.tree, "src/a.txt", &[]) {
        Ok(fd::Rel::Bytes(bytes)) => bytes,
        Ok(_) => return Err("bound"),
        Err(Stop::Escape) => return Err("symlink-escape"),
        Err(Stop::Alias) => return Err("hardlink-escape"),
        Err(Stop::Leak) => return Err("private-leakage"),
        Err(_) => return Err("bound"),
    };
    if private_bytes(&bytes) {
        return Err("private-leakage");
    }
    if bytes != postimage {
        return Err("observed-mismatch");
    }
    Ok(bytes)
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

/// The change id bound to the foreign postimage this landing writes.
pub(super) fn bound_change(postimage: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"sim-world-land-change-v1\n");
    hasher.update(postimage);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn postimage_digest(bytes: &[u8]) -> String {
    digest(Some(bytes))
}

fn digest(bytes: Option<&[u8]>) -> String {
    let Some(bytes) = bytes else {
        return String::new();
    };
    let hash = Sha256::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}
