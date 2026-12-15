// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Version order and directory identity for one installed release.

use std::io::Write;
use std::path::Path;

pub(super) fn supersedes(incoming: &str, stored: &str) -> bool {
    match (rank(incoming), rank(stored)) {
        (Some(next), Some(prior)) => next > prior,
        _ => false,
    }
}

pub(super) fn ranked(version: &str) -> bool {
    rank(version).is_some()
}

fn rank(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((major, minor, patch))
}

pub(super) fn lock_directory(root: &Path) -> Result<std::os::fd::OwnedFd, &'static str> {
    let file = rustix::fs::open(
        root,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|_| "binding root")?;
    rustix::fs::flock(&file, rustix::fs::FlockOperation::LockExclusive)
        .map_err(|_| "binding write")?;
    Ok(file)
}

pub(super) enum NameKind {
    Missing,
    Directory,
    Other,
}

pub(super) fn name_kind(dir: &std::os::fd::OwnedFd, name: &str) -> Result<NameKind, &'static str> {
    match rustix::fs::statat(dir, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => {
            if rustix::fs::FileType::from_raw_mode(stat.st_mode).is_dir() {
                Ok(NameKind::Directory)
            } else {
                Ok(NameKind::Other)
            }
        }
        Err(rustix::io::Errno::NOENT) => Ok(NameKind::Missing),
        Err(_) => Err("binding write"),
    }
}

pub(super) fn unlink_name(dir: &std::os::fd::OwnedFd, name: &str) -> Result<(), &'static str> {
    rustix::fs::unlinkat(dir, name, rustix::fs::AtFlags::empty()).map_err(|_| "binding write")
}

pub(super) fn create_exclusive(
    dir: &std::os::fd::OwnedFd,
    name: &str,
    bytes: &[u8],
) -> Result<(), &'static str> {
    let fd = rustix::fs::openat(
        dir,
        name,
        rustix::fs::OFlags::WRONLY
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::EXCL
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .map_err(|_| "binding write")?;
    let mut file = std::fs::File::from(fd);
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        let _ = unlink_name(dir, name);
        return Err("binding write");
    }
    Ok(())
}

pub(super) fn rename_name(
    dir: &std::os::fd::OwnedFd,
    from: &str,
    to: &str,
) -> Result<(), &'static str> {
    rustix::fs::renameat(dir, from, dir, to).map_err(|_| "binding write")
}

pub(super) fn same_extract(found: Option<&Path>, candidate: &Path) -> bool {
    let Some(found) = found else {
        return false;
    };
    if found.file_name() != candidate.file_name() {
        return false;
    }
    let Ok(left) = std::fs::metadata(found) else {
        return false;
    };
    let Ok(right) = std::fs::metadata(candidate) else {
        return false;
    };
    std::os::unix::fs::MetadataExt::dev(&left) == std::os::unix::fs::MetadataExt::dev(&right)
        && std::os::unix::fs::MetadataExt::ino(&left) == std::os::unix::fs::MetadataExt::ino(&right)
}
