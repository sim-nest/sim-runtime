// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Birth and ancestor checks for one provisioned checkout.
//!
//! The seal is the record that provision created the directories. The parent,
//! the checkout, the lock, and the seal are one creation: a checkout born
//! earlier than that span is refused. Content inside the checkout has to be
//! born at or after that seal and owned by the creating uid. An ancestor
//! that another user can rename is refused.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, CWD, StatxFlags, statx};
use sha2::{Digest, Sha256};

use super::Stop;

pub(super) fn ancestors_hold(checkout: &Path) -> Result<(), Stop> {
    let me = super::creator_uid()?;
    let parent = absolute_parent(checkout)?;
    let mut current = parent.clone();
    while let Some(up) = current.parent() {
        if up.as_os_str().is_empty() {
            break;
        }
        let up_meta = fs::symlink_metadata(up).map_err(|_| Stop::Custody)?;
        if up_meta.file_type().is_symlink() || !up_meta.is_dir() {
            return Err(Stop::Custody);
        }
        let child_uid = match fs::symlink_metadata(&current) {
            Ok(child) => {
                if child.file_type().is_symlink() {
                    return Err(Stop::Escape);
                }
                child.uid()
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && current == parent => me,
            Err(_) => return Err(Stop::Custody),
        };
        if ancestor_can_rename(&up_meta, child_uid, me) {
            return Err(Stop::Custody);
        }
        current = up.to_path_buf();
    }
    Ok(())
}

/// An ordinary user who is not the caller can rename `child_uid`'s entry.
///
/// A directory owner who is not the caller and not root can change the
/// mode, so the current write bit is not the test. Root's write bit on
/// `/` and `/home` is the host's own authority. A sticky bit stops other
/// users; it does not stop the directory owner.
fn ancestor_can_rename(ancestor: &fs::Metadata, child_uid: u32, me: u32) -> bool {
    ancestor_owner_can_rename(ancestor.uid(), ancestor.mode(), child_uid, me)
}

fn ancestor_owner_can_rename(owner: u32, mode: u32, child_uid: u32, me: u32) -> bool {
    if owner != me && owner != 0 {
        return true;
    }
    let others_can_rename = mode & 0o022 != 0;
    let sticky = mode & 0o1000 != 0;
    others_can_rename && !(sticky && child_uid == me)
}

/// The opened descriptor is still the inode at `path`.
pub(super) fn same_opened(file: &File, path: &Path, directory: bool) -> Result<(), Stop> {
    let held = file.metadata().map_err(|_| Stop::Custody)?;
    let live = fs::symlink_metadata(path).map_err(|_| Stop::Custody)?;
    if live.file_type().is_symlink() {
        return Err(Stop::Custody);
    }
    let kind_ok = if directory {
        live.is_dir()
    } else {
        live.is_file()
    };
    if !kind_ok || live.dev() != held.dev() || live.ino() != held.ino() {
        return Err(Stop::Custody);
    }
    Ok(())
}

pub(super) fn witness_matches(parent: &Path, checkout: &Path, witness: &str) -> Result<(), Stop> {
    let path = super::marker_path(parent, checkout, ".sim-land.lock")?;
    let bytes = read_private(&path)?;
    if witness_hash(&bytes) != witness {
        return Err(Stop::Custody);
    }
    Ok(())
}

/// How long provision may take from the parent birth to the seal birth.
const CREATION_SPAN_SEC: i64 = 8;

pub(super) fn created_with_seal(parent: &Path, checkout: &Path) -> Result<(), Stop> {
    let parent_born = birth(parent)?;
    let checkout_born = birth(checkout)?;
    let lock = super::marker_path(parent, checkout, ".sim-land.lock")?;
    let seal = super::marker_path(parent, checkout, ".sim-land.seal")?;
    let lock_born = birth(&lock)?;
    let seal_born = birth(&seal)?;
    if checkout_born < parent_born || lock_born < checkout_born || seal_born < lock_born {
        return Err(Stop::Custody);
    }
    if !within_span(parent_born, seal_born) {
        return Err(Stop::Custody);
    }
    Ok(())
}

fn within_span(earlier: (i64, u32), later: (i64, u32)) -> bool {
    if later < earlier {
        return false;
    }
    let mut sec = later.0 - earlier.0;
    let mut nsec = later.1 as i64 - earlier.1 as i64;
    if nsec < 0 {
        sec -= 1;
        nsec += 1_000_000_000;
    }
    sec < CREATION_SPAN_SEC || (sec == CREATION_SPAN_SEC && nsec == 0)
}

pub(super) fn contents_follow_seal(checkout: &Path) -> Result<(), Stop> {
    let parent = super::parent_dir(checkout)?;
    let seal = super::marker_path(&parent, checkout, ".sim-land.seal")?;
    let born = birth(&seal)?;
    walk_born(checkout, born, 0)
}

pub(super) fn witness_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        hex.push(char::from(b"0123456789abcdef"[(byte & 0x0f) as usize]));
    }
    hex
}

pub(super) fn random_witness() -> Result<Vec<u8>, Stop> {
    let mut file = File::open("/dev/urandom").map_err(|_| Stop::Custody)?;
    let mut bytes = vec![0_u8; 32];
    file.read_exact(&mut bytes).map_err(|_| Stop::Custody)?;
    Ok(bytes)
}

fn absolute_parent(checkout: &Path) -> Result<PathBuf, Stop> {
    let parent = super::parent_dir(checkout)?;
    let mut absolute = if parent.is_absolute() {
        parent
    } else {
        std::env::current_dir()
            .map_err(|_| Stop::Custody)?
            .join(parent)
    };
    if absolute.file_name().is_some_and(|name| name == ".") {
        absolute.pop();
    }
    Ok(absolute)
}

pub(super) fn birth(path: &Path) -> Result<(i64, u32), Stop> {
    let stat = statx(CWD, path, AtFlags::SYMLINK_NOFOLLOW, StatxFlags::BTIME)
        .map_err(|_| Stop::Custody)?;
    if stat.stx_mask & StatxFlags::BTIME.bits() == 0 {
        return Err(Stop::Custody);
    }
    Ok((stat.stx_btime.tv_sec, stat.stx_btime.tv_nsec))
}

fn read_private(path: &Path) -> Result<Vec<u8>, Stop> {
    let meta = fs::symlink_metadata(path).map_err(|_| Stop::Custody)?;
    if meta.file_type().is_symlink()
        || !meta.is_file()
        || meta.uid() != super::creator_uid()?
        || meta.nlink() != 1
        || meta.mode() & 0o077 != 0
    {
        return Err(Stop::Custody);
    }
    let mut file = File::open(path).map_err(|_| Stop::Custody)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Custody)?;
    Ok(bytes)
}

fn walk_born(dir: &Path, seal_born: (i64, u32), depth: u32) -> Result<(), Stop> {
    if depth > 16 {
        return Err(Stop::Custody);
    }
    let entries = fs::read_dir(dir).map_err(|_| Stop::Custody)?;
    for entry in entries {
        let entry = entry.map_err(|_| Stop::Custody)?;
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err(Stop::Custody),
        };
        let born = birth(&path)?;
        if born < seal_born || meta.uid() != super::creator_uid()? {
            return Err(Stop::Custody);
        }
        if meta.file_type().is_symlink() || !meta.is_dir() {
            continue;
        }
        walk_born(&path, seal_born, depth + 1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File, OpenOptions};
    use std::io::Write;
    use std::path::PathBuf;

    use super::{ancestor_owner_can_rename, same_opened};

    #[test]
    fn a_stranger_owner_can_rename_without_a_write_bit() {
        assert!(ancestor_owner_can_rename(1002, 0o555, 1001, 1001));
        assert!(!ancestor_owner_can_rename(0, 0o755, 1001, 1001));
        assert!(!ancestor_owner_can_rename(1001, 0o700, 1001, 1001));
        assert!(!ancestor_owner_can_rename(0, 0o1777, 1001, 1001));
        assert!(ancestor_owner_can_rename(0, 0o777, 1001, 1001));
    }

    #[test]
    fn a_replaced_marker_is_not_the_opened_inode() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/lc07-same-opened");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let path = root.join("marker");
        let mut created = File::create(&path).unwrap();
        created.write_all(b"one").unwrap();
        let held = OpenOptions::new().read(true).open(&path).unwrap();
        let moved = root.join("moved");
        fs::rename(&path, &moved).unwrap();
        File::create(&path).unwrap().write_all(b"two").unwrap();
        assert!(same_opened(&held, &path, false).is_err());
        assert!(same_opened(&held, &moved, false).is_ok());
        drop(held);
        let _ = fs::remove_dir_all(&root);
    }
}
