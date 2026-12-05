// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Owner admission for one caller-selected checkout.
//!
//! The parent must already be owned by this process and closed to every
//! other user. The checkout must be owned by this process and writable by
//! that owner. A visible writable descriptor or shared mapping refuses the
//! call. Those checks are reads. Only an admitted checkout creates the
//! parent lock, and the lock is held by the caller through the read-back.
//! An individual `EACCES` is not a visible writer. A failure to read this
//! process's own descriptor table refuses the call.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{
    AtFlags, CWD, FileType, FlockOperation, Mode, OFlags, flock, fstat, open, statat,
};
use rustix::io::Errno;

use super::super::Stop;
use super::super::fd::{self, Root};

const WALK_DEPTH: u32 = 16;
const WALK_INODES: usize = 4096;

pub(super) struct Session {
    file: File,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = flock(&self.file, FlockOperation::Unlock);
    }
}

/// The caller path must still be the directory opened before publication.
pub(super) fn same_directory(root: &Root, path: &Path) -> Result<(), Stop> {
    let opened = fstat(fd::root_fd(root)).map_err(|_| Stop::Bound)?;
    let live = match statat(CWD, path, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(_) => return Err(Stop::Bound),
    };
    let kind = FileType::from_raw_mode(live.st_mode);
    if kind.is_symlink()
        || !kind.is_dir()
        || live.st_dev != opened.st_dev
        || live.st_ino != opened.st_ino
    {
        return Err(Stop::Escape);
    }
    Ok(())
}

/// `.git` must be the real directory named by the caller path.
pub(super) fn git_directory(root: &Path) -> Result<(), Stop> {
    match open(
        root.join(".git"),
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let stat = fstat(&fd).map_err(|_| Stop::Bound)?;
            if FileType::from_raw_mode(stat.st_mode).is_dir() {
                Ok(())
            } else {
                Err(Stop::Escape)
            }
        }
        Err(Errno::LOOP) | Err(Errno::NOTDIR) | Err(Errno::XDEV) => Err(Stop::Escape),
        Err(_) => Err(Stop::Bound),
    }
}

/// Admits the checkout, then locks its parent.
///
/// A shared parent, a checkout this owner cannot write, or a visible writer
/// returns before the lock file exists.
pub(super) fn admit(path: &Path, root: &Root) -> Result<Session, Stop> {
    same_directory(root, path)?;
    protected(path)?;
    establish(root, path, &[])?;
    let session = lock_parent(path)?;
    same_directory(root, path)?;
    protected(path)?;
    establish(root, path, &[])?;
    Ok(session)
}

/// Refuses a visible writable descriptor or shared mapping.
pub(super) fn establish(root: &Root, path: &Path, own: &[i32]) -> Result<(), Stop> {
    let watched = census(root, path)?;
    let pid = std::process::id().to_string();
    scan_all(&watched, own, &pid)
}

fn protected(path: &Path) -> Result<(), Stop> {
    let me = fs::metadata("/proc/self").map_err(|_| Stop::Custody)?.uid();
    let parent = path.parent().ok_or(Stop::Custody)?;
    let parent_meta = fs::symlink_metadata(parent).map_err(|_| Stop::Custody)?;
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return Err(Stop::Custody);
    }
    let parent_mode = parent_meta.mode();
    if parent_meta.uid() != me || parent_mode & 0o077 != 0 || parent_mode & 0o700 != 0o700 {
        return Err(Stop::Custody);
    }
    let meta = fs::symlink_metadata(path).map_err(|_| Stop::Custody)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(Stop::Escape);
    }
    let mode = meta.mode();
    if meta.uid() != me || mode & 0o300 != 0o300 {
        return Err(Stop::Custody);
    }
    Ok(())
}

fn lock_parent(path: &Path) -> Result<Session, Stop> {
    let parent = path.parent().ok_or(Stop::Custody)?;
    let name = path.file_name().ok_or(Stop::Custody)?;
    let mut lock_name = std::ffi::OsString::from(".");
    lock_name.push(name);
    lock_name.push(".sim-land.lock");
    let fd = open(
        parent.join(lock_name),
        OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )
    .map_err(|_| Stop::Custody)?;
    let file = File::from(fd);
    flock(&file, FlockOperation::LockExclusive).map_err(|_| Stop::Custody)?;
    Ok(Session { file })
}

fn census(root: &Root, path: &Path) -> Result<Vec<(u64, u64)>, Stop> {
    same_directory(root, path)?;
    let mut watched = Vec::new();
    let stat = fstat(fd::root_fd(root)).map_err(|_| Stop::Bound)?;
    watched.push((stat.st_dev, stat.st_ino));
    walk(path, stat.st_dev, 0, &mut watched)?;
    Ok(watched)
}

fn walk(dir: &Path, root_dev: u64, depth: u32, watched: &mut Vec<(u64, u64)>) -> Result<(), Stop> {
    if depth > WALK_DEPTH || watched.len() > WALK_INODES {
        return Err(Stop::Custody);
    }
    let entries = fs::read_dir(dir).map_err(|_| Stop::Custody)?;
    for entry in entries {
        let entry = entry.map_err(|_| Stop::Custody)?;
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(_) => return Err(Stop::Custody),
        };
        watched.push((meta.dev(), meta.ino()));
        if meta.file_type().is_symlink() || !meta.is_dir() || meta.dev() != root_dev {
            continue;
        }
        walk(&entry.path(), root_dev, depth + 1, watched)?;
    }
    Ok(())
}

fn scan_all(watched: &[(u64, u64)], own: &[i32], self_pid: &str) -> Result<(), Stop> {
    let me = fs::metadata("/proc/self").map_err(|_| Stop::Custody)?.uid();
    let entries = fs::read_dir("/proc").map_err(|_| Stop::Custody)?;
    for entry in entries {
        let entry = entry.map_err(|_| Stop::Custody)?;
        let name = entry.file_name();
        let Some(pid) = name.to_str() else {
            continue;
        };
        if !pid.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        scan_pid(pid, me, watched, own, self_pid)?;
    }
    Ok(())
}

fn scan_pid(
    pid: &str,
    me: u32,
    watched: &[(u64, u64)],
    own: &[i32],
    self_pid: &str,
) -> Result<(), Stop> {
    let mine = pid == self_pid;
    let meta = match fs::metadata(format!("/proc/{pid}")) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound && !mine => return Ok(()),
        Err(_) if mine => return Err(Stop::Custody),
        Err(_) => return Ok(()),
    };
    if meta.uid() != me {
        return Ok(());
    }
    if mapped_writer(pid, watched, mine)? {
        return Err(Stop::Custody);
    }
    let entries = match fs::read_dir(format!("/proc/{pid}/fd")) {
        Ok(entries) => entries,
        Err(_) if mine => return Err(Stop::Custody),
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(_) => return hidden_table(pid, me),
    };
    let mut numbers = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err)
                if err.kind() == ErrorKind::NotFound
                    || err.kind() == ErrorKind::PermissionDenied =>
            {
                continue;
            }
            Err(_) if mine => return Err(Stop::Custody),
            Err(_) => continue,
        };
        let name = entry.file_name();
        let Some(text) = name.to_str() else {
            if mine {
                return Err(Stop::Custody);
            }
            continue;
        };
        let Ok(number) = text.parse::<i32>() else {
            if mine {
                return Err(Stop::Custody);
            }
            continue;
        };
        numbers.push(number);
    }
    for number in numbers {
        if mine && own.contains(&number) {
            continue;
        }
        let Some(stat) = holder(pid, number, mine)? else {
            continue;
        };
        if !watched
            .iter()
            .any(|item| item.0 == stat.st_dev && item.1 == stat.st_ino)
        {
            continue;
        }
        if writable(pid, number, mine)? {
            return Err(Stop::Custody);
        }
    }
    Ok(())
}

/// A table this user owns and cannot read hides a writer. Another user's
/// table is not a visible writer.
fn hidden_table(pid: &str, me: u32) -> Result<(), Stop> {
    match fs::metadata(format!("/proc/{pid}/fd")) {
        Ok(meta) if meta.uid() != me => Ok(()),
        Ok(_) => Err(Stop::Custody),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Ok(()),
    }
}

fn holder(pid: &str, number: i32, mine: bool) -> Result<Option<rustix::fs::Stat>, Stop> {
    let path = format!("/proc/{pid}/fd/{number}");
    match open(&path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty()) {
        Ok(fd) => Ok(Some(fstat(&fd).map_err(|_| Stop::Custody)?)),
        Err(Errno::NOENT) | Err(Errno::ACCESS) => Ok(None),
        Err(_) if mine => Err(Stop::Custody),
        Err(_) => Ok(None),
    }
}

fn writable(pid: &str, number: i32, mine: bool) -> Result<bool, Stop> {
    let path = format!("/proc/{pid}/fdinfo/{number}");
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err)
            if err.kind() == ErrorKind::NotFound || err.kind() == ErrorKind::PermissionDenied =>
        {
            return Ok(false);
        }
        Err(_) if mine => return Err(Stop::Custody),
        Err(_) => return Ok(false),
    };
    let Some(line) = text.lines().find(|line| line.starts_with("flags:")) else {
        return Err(Stop::Custody);
    };
    let flags = u32::from_str_radix(line.trim_start_matches("flags:").trim(), 8)
        .map_err(|_| Stop::Custody)?;
    Ok(flags & 0o3 != 0)
}

fn mapped_writer(pid: &str, watched: &[(u64, u64)], mine: bool) -> Result<bool, Stop> {
    let text = match fs::read_to_string(format!("/proc/{pid}/maps")) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::PermissionDenied => return Ok(false),
        Err(_) if mine => return Err(Stop::Custody),
        Err(_) => return Ok(false),
    };
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(perms) = parts.nth(1) else {
            continue;
        };
        let bytes = perms.as_bytes();
        if bytes.len() < 4 || bytes[1] != b'w' || bytes[3] != b's' {
            continue;
        }
        let Some(_offset) = parts.next() else {
            return Err(Stop::Custody);
        };
        let Some(dev) = parts.next() else {
            return Err(Stop::Custody);
        };
        let Some(inode) = parts.next() else {
            return Err(Stop::Custody);
        };
        let Some((major, minor)) = dev.split_once(':') else {
            return Err(Stop::Custody);
        };
        let Ok(major) = u32::from_str_radix(major, 16) else {
            return Err(Stop::Custody);
        };
        let Ok(minor) = u32::from_str_radix(minor, 16) else {
            return Err(Stop::Custody);
        };
        let Ok(inode) = inode.parse::<u64>() else {
            return Err(Stop::Custody);
        };
        if inode == 0 {
            continue;
        }
        let dev = rustix::fs::makedev(major, minor);
        if watched.iter().any(|item| item.0 == dev && item.1 == inode) {
            return Ok(true);
        }
    }
    Ok(false)
}
