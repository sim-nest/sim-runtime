// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Version order and directory identity for one installed release.

use std::path::Path;

pub(super) fn supersedes(incoming: &str, stored: &str) -> bool {
    match (rank(incoming), rank(stored)) {
        (Some(next), Some(prior)) => next > prior,
        _ => false,
    }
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

pub(super) fn same_extract(found: Option<&Path>, candidate: &Path) -> bool {
    let Some(found) = found else {
        return false;
    };
    let Ok(left) = std::fs::metadata(found) else {
        return false;
    };
    let Ok(right) = std::fs::metadata(candidate) else {
        return false;
    };
    std::os::unix::fs::MetadataExt::dev(&left) == std::os::unix::fs::MetadataExt::dev(&right)
        && std::os::unix::fs::MetadataExt::ino(&left) == std::os::unix::fs::MetadataExt::ino(&right)
}
