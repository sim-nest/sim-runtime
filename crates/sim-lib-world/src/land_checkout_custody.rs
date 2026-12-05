// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Owner publication for one caller-selected directory.
//!
//! Admission reads the seal created with the checkout and accepts only the
//! owner that created it. The parent lock already exists and is held through
//! the read-back. The content write is
//! the next step after the caller path is checked against the pinned inode.
//! A path that names a different inode is classified and left unchanged.

#[path = "land_checkout_custody_guard.rs"]
mod guard;
#[path = "land_checkout_custody_open.rs"]
mod open;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::path::Path;

use rustix::fs::{AtFlags, CWD, FileType, fstat, statat};
use rustix::io::Errno;

pub(super) struct Hold {
    _session: guard::Session,
}

pub(super) fn git_directory(root: &Path) -> Result<(), super::Stop> {
    guard::git_directory(root)
}

/// Holds the parent lock across a rollback or an interrupt classification.
pub(super) fn provision(checkout: &Path) -> Result<(), super::Stop> {
    guard::provision(checkout)
}

pub(super) fn require_provisioned(checkout: &Path) -> Result<(), super::Stop> {
    guard::require_provisioned(checkout)
}

pub(super) fn admit(seen: &super::Observed) -> Result<Hold, super::Stop> {
    Ok(Hold {
        _session: guard::admit(&seen.root, &seen.tree)?,
    })
}

pub(super) enum Decision {
    Landed(Vec<u8>),
    Already(Vec<u8>),
}

/// Publishes the postimage on the caller-selected checkout.
///
/// `BeforeRevise` runs first, so a rename or a root swap is visible to the
/// decision. A name that no longer matches the pin is classified with no
/// lock and no content write. Admission is the next decision. The parent
/// lock stays held through the read-back.
pub(super) fn publish(
    seen: &mut super::Observed,
    postimage: &[u8],
) -> Result<Decision, super::Stop> {
    let pin = seen.pin.as_ref().ok_or(super::Stop::Bound)?;
    super::fd::fire(&seen.root, super::fd::Interval::BeforeRevise);
    if !super::fd::names_pin(&seen.src, pin)? {
        return standing(&seen.src);
    }
    let session = guard::admit(&seen.root, &seen.tree)?;
    let mut writer = super::fd::open_writer(&seen.tree, pin)?;
    if !super::fd::names_pin(&seen.src, &writer)? {
        return standing(&seen.src);
    }
    guard::same_directory(&seen.tree, &seen.root)?;
    revise(&mut writer, seen, postimage, &session)
}

fn revise(
    writer: &mut File,
    seen: &mut super::Observed,
    postimage: &[u8],
    session: &guard::Session,
) -> Result<Decision, super::Stop> {
    confirm_partial(&seen.src)?;
    if !super::fd::names_pin(&seen.src, writer)? {
        return standing(&seen.src);
    }
    guard::same_directory(&seen.tree, &seen.root)?;
    if !path_names_writer(&seen.root, writer)? {
        return standing(&seen.src);
    }
    guard::establish(&seen.tree, &seen.root, &[writer.as_raw_fd()])?;
    // These peeked bytes only choose whether the pre-lease hook runs.
    // The write decision reads again after the lease is held.
    let peeked = read_file(writer)?;
    if super::private_bytes(&peeked) {
        return Err(super::Stop::Leak);
    }
    if !matches!(super::fd::class_pin(writer)?, super::fd::PinClass::Single) {
        return Err(super::Stop::Alias);
    }
    confirm_rest(seen)?;
    if peeked != postimage {
        guard::establish(&seen.tree, &seen.root, &[writer.as_raw_fd()])?;
        if !super::fd::names_pin(&seen.src, writer)? {
            return standing(&seen.src);
        }
        guard::same_directory(&seen.tree, &seen.root)?;
        super::fd::fire(&seen.root, super::fd::Interval::BeforeOverwrite);
        guard::still_bound(session, &seen.root)?;
        if !path_names_writer(&seen.root, writer)? {
            return standing(&seen.src);
        }
    }
    drop(seen.pin.take());
    let sole = open::acquire(writer)?;
    classify_held(writer, seen, postimage, &sole, session)
}

fn classify_held(
    writer: &mut File,
    seen: &mut super::Observed,
    postimage: &[u8],
    sole: &open::OpenGuard,
    session: &guard::Session,
) -> Result<Decision, super::Stop> {
    sole.held()?;
    let current = read_file(writer)?;
    sole.held()?;
    if super::private_bytes(&current) {
        return Err(super::Stop::Leak);
    }
    if !matches!(super::fd::class_pin(writer)?, super::fd::PinClass::Single) {
        return Err(super::Stop::Alias);
    }
    if current == postimage {
        return Ok(Decision::Already(current));
    }
    if current != super::FOREIGN {
        return Err(super::Stop::Bound);
    }
    guard::still_bound(session, &seen.root)?;
    if !path_names_writer(&seen.root, writer)? {
        return standing(&seen.src);
    }
    let read_back = match overwrite(writer, postimage, sole) {
        Ok(bytes) => bytes,
        Err(super::Stop::Custody) => return Err(super::Stop::Custody),
        Err(stop) => {
            if sole.held().is_ok() {
                restore(writer, &current, sole)?;
            }
            return Err(stop);
        }
    };
    if let Err(stop) = committed(writer, seen, &read_back, postimage) {
        if sole.held().is_ok() {
            restore(writer, &current, sole)?;
        }
        return Err(stop);
    }
    if sole.held().is_err() {
        return Err(super::Stop::Bound);
    }
    Ok(Decision::Landed(read_back))
}

/// Creates the rollback's unnamed inode only while the target lease is held.
pub(super) fn stage_rollback(seen: &mut super::Observed) -> Result<(), super::Stop> {
    let pin = seen.pin.as_ref().ok_or(super::Stop::Bound)?;
    let writer = super::fd::open_writer(&seen.tree, pin)?;
    drop(seen.pin.take());
    let sole = open::acquire(&writer)?;
    sole.held()?;
    super::fd::hold_closed(&seen.src, &seen.current)?;
    sole.held().map_err(|_| super::Stop::Bound)
}

fn path_names_writer(root: &Path, writer: &File) -> Result<bool, super::Stop> {
    let live = fstat(writer).map_err(|_| super::Stop::Bound)?;
    let path = root.join("src/a.txt");
    match statat(CWD, path, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(named) => {
            let kind = FileType::from_raw_mode(named.st_mode);
            if kind.is_symlink() {
                return Err(super::Stop::Escape);
            }
            Ok(kind.is_file() && named.st_dev == live.st_dev && named.st_ino == live.st_ino)
        }
        Err(Errno::NOENT) => Ok(false),
        Err(_) => Err(super::Stop::Bound),
    }
}

fn standing(src: &super::fd::Src) -> Result<Decision, super::Stop> {
    match super::fd::class_target(src)? {
        super::fd::Target::File { bytes, .. } if super::private_bytes(&bytes) => {
            Err(super::Stop::Leak)
        }
        super::fd::Target::Alias(_) => Err(super::Stop::Alias),
        super::fd::Target::File { .. } => Err(super::Stop::Bound),
    }
}

fn committed(
    writer: &mut File,
    seen: &super::Observed,
    read_back: &[u8],
    postimage: &[u8],
) -> Result<(), super::Stop> {
    if read_back != postimage || super::private_bytes(read_back) {
        return Err(super::Stop::Bound);
    }
    if super::fd::post_stat_failed() {
        return Err(super::Stop::Bound);
    }
    match super::fd::class_pin(writer) {
        Ok(super::fd::PinClass::Single) => {}
        Ok(_) => return Err(super::Stop::Alias),
        Err(stop) => return Err(stop),
    }
    if !super::fd::names_pin(&seen.src, writer)? {
        return Err(super::Stop::Bound);
    }
    confirm_rest(seen)?;
    confirm_partial(&seen.src)
}

fn confirm_partial(src: &super::fd::Src) -> Result<(), super::Stop> {
    match super::fd::class_partial(src)? {
        super::fd::Class::Absent => Ok(()),
        super::fd::Class::File(bytes) if super::private_bytes(&bytes) => Err(super::Stop::Leak),
        super::fd::Class::File(_) => Ok(()),
        super::fd::Class::Link => Err(super::Stop::Escape),
        super::fd::Class::Alias(_) => Err(super::Stop::Alias),
    }
}

fn confirm_rest(seen: &super::Observed) -> Result<(), super::Stop> {
    confirm_rel(&seen.tree, super::DIRT, &seen.dirt)?;
    confirm_rel(&seen.tree, super::GENERATED, &seen.generated)?;
    confirm_head(&seen.tree, &seen.head)
}

fn confirm_rel(
    tree: &super::fd::Root,
    rel: &str,
    before: &Option<Vec<u8>>,
) -> Result<(), super::Stop> {
    match super::fd::read_rel(tree, rel, &[])? {
        super::fd::Rel::Bytes(bytes) if super::private_bytes(&bytes) => Err(super::Stop::Leak),
        super::fd::Rel::Bytes(bytes) if before.as_ref() == Some(&bytes) => Ok(()),
        super::fd::Rel::Missing if before.is_none() => Ok(()),
        super::fd::Rel::Bytes(_) | super::fd::Rel::Missing | super::fd::Rel::Skipped => {
            Err(super::Stop::Bound)
        }
    }
}

fn confirm_head(tree: &super::fd::Root, expected: &str) -> Result<(), super::Stop> {
    let bytes = match super::fd::read_rel(tree, ".git/HEAD", &[])? {
        super::fd::Rel::Bytes(bytes) => bytes,
        super::fd::Rel::Missing | super::fd::Rel::Skipped => return Err(super::Stop::Bound),
    };
    let text = String::from_utf8(bytes).map_err(|_| super::Stop::Bound)?;
    let text = text.trim();
    if let Some(rest) = text.strip_prefix("ref: ") {
        let rel = format!(".git/{rest}");
        return match super::fd::read_rel(tree, &rel, &[])? {
            super::fd::Rel::Bytes(bytes) => {
                let got = String::from_utf8(bytes).map_err(|_| super::Stop::Bound)?;
                if got.trim() == expected {
                    Ok(())
                } else {
                    Err(super::Stop::Bound)
                }
            }
            super::fd::Rel::Missing => packed_ref(tree, rest, expected),
            super::fd::Rel::Skipped => Err(super::Stop::Bound),
        };
    }
    if text == expected {
        Ok(())
    } else {
        Err(super::Stop::Bound)
    }
}

fn packed_ref(tree: &super::fd::Root, name: &str, expected: &str) -> Result<(), super::Stop> {
    let bytes = match super::fd::read_rel(tree, ".git/packed-refs", &[])? {
        super::fd::Rel::Bytes(bytes) => bytes,
        super::fd::Rel::Missing | super::fd::Rel::Skipped => return Err(super::Stop::Bound),
    };
    let text = String::from_utf8(bytes).map_err(|_| super::Stop::Bound)?;
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(found) = parts.next() else {
            continue;
        };
        if found == name && hash == expected {
            return Ok(());
        }
    }
    Err(super::Stop::Bound)
}

fn restore(file: &mut File, original: &[u8], sole: &open::OpenGuard) -> Result<(), super::Stop> {
    sole.held().map_err(|_| super::Stop::Bound)?;
    let back = match overwrite(file, original, sole) {
        Ok(bytes) => bytes,
        Err(super::Stop::Custody) => return Err(super::Stop::Bound),
        Err(stop) => return Err(stop),
    };
    if back == original {
        Ok(())
    } else {
        Err(super::Stop::Bound)
    }
}

fn overwrite(
    file: &mut File,
    bytes: &[u8],
    sole: &open::OpenGuard,
) -> Result<Vec<u8>, super::Stop> {
    sole.held()?;
    file.seek(SeekFrom::Start(0))
        .map_err(|_| super::Stop::Bound)?;
    if file.write_all(bytes).is_err() {
        return Err(super::Stop::Bound);
    }
    let len = u64::try_from(bytes.len()).map_err(|_| super::Stop::Bound)?;
    if file.set_len(len).is_err() {
        return Err(super::Stop::Bound);
    }
    if sole.held().is_err() {
        return Err(super::Stop::Bound);
    }
    let got = read_file(file)?;
    if sole.held().is_err() {
        return Err(super::Stop::Bound);
    }
    Ok(got)
}

fn read_file(file: &mut File) -> Result<Vec<u8>, super::Stop> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| super::Stop::Bound)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|_| super::Stop::Bound)?;
    Ok(bytes)
}
