// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Owner admission for one caller-selected checkout.
//!
//! `provision` creates the protected parent and the checkout together.
//! The seal names the creating owner, their device and inode numbers, and
//! the parent directory's timestamp. It also names the directory birth and
//! a witness written into the lock file. Admission accepts only that owner.
//! Content born before the seal is refused. A checkout born earlier than
//! its seal is refused, and so is an ancestor another user can rename. A
//! provision failure does not delete the parent. A visible writable
//! descriptor or shared mapping refuses the call. Those checks are reads.
//! The lock file is created with the checkout, and an admitted call holds
//! it through the read-back. An individual `EACCES` is not a visible writer.
//! A failure to read this process's own descriptor table refuses the call.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rustix::fs::{
    AtFlags, CWD, FileType, FlockOperation, Mode, OFlags, flock, fstat, mkdir, open, statat,
};
use rustix::io::Errno;

use super::super::Stop;
use super::super::fd::{self, Root};

#[path = "land_checkout_custody_origin.rs"]
mod origin;

const WALK_DEPTH: u32 = 16;
const WALK_INODES: usize = 4096;

pub(super) struct Session {
    file: File,
    parent: File,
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

/// Creates `checkout` and its parent. The parent must not already exist.
///
/// The directory mode is set by `mkdir`. The seal is written after both
/// names and the lock file exist, and it records the creating owner and the
/// parent timestamp from that moment. A later rename, chmod, or new parent
/// name changes that timestamp and admission refuses. A refusal before any
/// name exists reports custody. A failure after a name exists leaves that
/// name and is not a custody refusal. This call does not delete the parent.
pub(super) fn provision(checkout: &Path) -> Result<(), Stop> {
    let parent = parent_dir(checkout)?;
    if fs::symlink_metadata(&parent).is_ok() {
        return Err(Stop::Custody);
    }
    origin::ancestors_hold(checkout)?;
    mkdir(&parent, Mode::from_raw_mode(0o700)).map_err(|_| Stop::Custody)?;
    if mkdir(checkout, Mode::from_raw_mode(0o700)).is_err() {
        return Err(Stop::Bound);
    }
    let lock_path = marker_path(&parent, checkout, ".sim-land.lock")?;
    let seal_path = marker_path(&parent, checkout, ".sim-land.seal")?;
    let lock = open(
        &lock_path,
        OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    );
    let seal = open(
        &seal_path,
        OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    );
    let (lock, seal) = match (lock, seal) {
        (Ok(lock), Ok(seal)) => (lock, seal),
        _ => return Err(Stop::Bound),
    };
    let witness = origin::random_witness().map_err(|_| Stop::Bound)?;
    let mut lock = File::from(lock);
    if lock.write_all(&witness).is_err() {
        return Err(Stop::Bound);
    }
    let sealed = seal_bytes(&parent, checkout, &witness).map_err(|_| Stop::Bound)?;
    let mut seal = File::from(seal);
    if seal.write_all(&sealed).is_err() {
        return Err(Stop::Bound);
    }
    match require_provisioned(checkout) {
        Ok(()) => Ok(()),
        Err(Stop::Escape) => Err(Stop::Escape),
        Err(_) => Err(Stop::Bound),
    }
}

/// Reads the provision seal. This creates nothing.
pub(super) fn require_provisioned(checkout: &Path) -> Result<(), Stop> {
    let parent = parent_dir(checkout)?;
    let meta = fs::symlink_metadata(checkout).map_err(|_| Stop::Custody)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(Stop::Escape);
    }
    let parent_meta = fs::symlink_metadata(&parent).map_err(|_| Stop::Custody)?;
    if parent_meta.file_type().is_symlink() || !parent_meta.is_dir() {
        return Err(Stop::Custody);
    }
    let me = creator_uid()?;
    if parent_meta.uid() != me || meta.uid() != me {
        return Err(Stop::Custody);
    }
    protected(checkout)?;
    let recorded = parse_seal(&read_seal(&parent, checkout)?)?;
    if recorded.owner != me
        || recorded.parent_dev != parent_meta.dev()
        || recorded.parent_ino != parent_meta.ino()
        || recorded.ctime != parent_meta.ctime()
        || recorded.ctime_nsec != parent_meta.ctime_nsec()
        || recorded.checkout_dev != meta.dev()
        || recorded.checkout_ino != meta.ino()
        || recorded.parent_birth != origin::birth(&parent)?
        || recorded.checkout_birth != origin::birth(checkout)?
    {
        return Err(Stop::Custody);
    }
    origin::ancestors_hold(checkout)?;
    origin::witness_matches(&parent, checkout, &recorded.witness)?;
    origin::created_with_seal(&parent, checkout)?;
    origin::contents_follow_seal(checkout)
}

/// Admits a provisioned checkout and locks the existing parent lock.
///
/// A missing seal, a moved parent, a shared mode, or a visible writer
/// returns before this call creates a name.
pub(super) fn admit(path: &Path, root: &Root) -> Result<Session, Stop> {
    same_directory(root, path)?;
    require_provisioned(path)?;
    establish(root, path, &[])?;
    let session = lock_parent(path)?;
    same_directory(root, path)?;
    require_provisioned(path)?;
    establish(root, path, &[])?;
    Ok(session)
}

/// The caller path's parent is still the directory admitted for this call.
pub(super) fn still_bound(session: &Session, checkout: &Path) -> Result<(), Stop> {
    let opened = fstat(&session.parent).map_err(|_| Stop::Bound)?;
    let parent = parent_dir(checkout)?;
    let live = statat(CWD, &parent, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| Stop::Bound)?;
    let kind = FileType::from_raw_mode(live.st_mode);
    if kind.is_symlink()
        || !kind.is_dir()
        || live.st_dev != opened.st_dev
        || live.st_ino != opened.st_ino
    {
        return Err(Stop::Escape);
    }
    let lock_path = marker_path(&parent, checkout, ".sim-land.lock")?;
    origin::same_opened(&session.file, &lock_path, false)?;
    require_provisioned(checkout)
}

/// Refuses a visible writable descriptor or shared mapping.
pub(super) fn establish(root: &Root, path: &Path, own: &[i32]) -> Result<(), Stop> {
    let watched = census(root, path)?;
    let pid = std::process::id().to_string();
    scan_all(&watched, own, &pid)
}

fn protected(path: &Path) -> Result<(), Stop> {
    let me = fs::metadata("/proc/self").map_err(|_| Stop::Custody)?.uid();
    let parent = parent_dir(path)?;
    let parent_meta = fs::symlink_metadata(&parent).map_err(|_| Stop::Custody)?;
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
    let parent = parent_dir(path)?;
    let lock_path = marker_path(&parent, path, ".sim-land.lock")?;
    let fd = open(
        &lock_path,
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| Stop::Custody)?;
    let file = File::from(fd);
    flock(&file, FlockOperation::LockExclusive).map_err(|_| Stop::Custody)?;
    let parent_file = open(
        &parent,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| Stop::Custody)?;
    let parent_file = File::from(parent_file);
    origin::same_opened(&file, &lock_path, false)?;
    origin::same_opened(&parent_file, &parent, true)?;
    Ok(Session {
        file,
        parent: parent_file,
    })
}

fn parent_dir(path: &Path) -> Result<PathBuf, Stop> {
    match path.parent() {
        None => Err(Stop::Custody),
        Some(parent) if parent.as_os_str().is_empty() => Ok(PathBuf::from(".")),
        Some(parent) => Ok(parent.to_path_buf()),
    }
}

fn marker_path(parent: &Path, checkout: &Path, suffix: &str) -> Result<PathBuf, Stop> {
    let name = checkout.file_name().ok_or(Stop::Custody)?;
    let mut marked = std::ffi::OsString::from(".");
    marked.push(name);
    marked.push(suffix);
    Ok(parent.join(marked))
}

fn creator_uid() -> Result<u32, Stop> {
    Ok(fs::metadata("/proc/self").map_err(|_| Stop::Custody)?.uid())
}

struct Seal {
    parent_dev: u64,
    parent_ino: u64,
    ctime: i64,
    ctime_nsec: i64,
    checkout_dev: u64,
    checkout_ino: u64,
    owner: u32,
    parent_birth: (i64, u32),
    checkout_birth: (i64, u32),
    witness: String,
}

fn seal_bytes(parent: &Path, checkout: &Path, witness: &[u8]) -> Result<Vec<u8>, Stop> {
    let parent_meta = fs::symlink_metadata(parent).map_err(|_| Stop::Custody)?;
    let checkout_meta = fs::symlink_metadata(checkout).map_err(|_| Stop::Custody)?;
    let owner = creator_uid()?;
    if parent_meta.uid() != owner || checkout_meta.uid() != owner {
        return Err(Stop::Custody);
    }
    let (parent_sec, parent_nsec) = origin::birth(parent)?;
    let (checkout_sec, checkout_nsec) = origin::birth(checkout)?;
    let witness = origin::witness_hash(witness);
    Ok(format!(
        "v2 {} {} {} {} {} {} {owner} {parent_sec} {parent_nsec} {checkout_sec} {checkout_nsec} {witness}\n",
        parent_meta.dev(),
        parent_meta.ino(),
        parent_meta.ctime(),
        parent_meta.ctime_nsec(),
        checkout_meta.dev(),
        checkout_meta.ino()
    )
    .into_bytes())
}

fn parse_seal(bytes: &[u8]) -> Result<Seal, Stop> {
    let text = std::str::from_utf8(bytes).map_err(|_| Stop::Custody)?;
    let Some(text) = text.strip_suffix('\n') else {
        return Err(Stop::Custody);
    };
    if text.contains('\n') {
        return Err(Stop::Custody);
    }
    let mut parts = text.split(' ');
    if parts.next() != Some("v2") {
        return Err(Stop::Custody);
    }
    let seal = Seal {
        parent_dev: parse_field(parts.next())?,
        parent_ino: parse_field(parts.next())?,
        ctime: parse_field(parts.next())?,
        ctime_nsec: parse_field(parts.next())?,
        checkout_dev: parse_field(parts.next())?,
        checkout_ino: parse_field(parts.next())?,
        owner: parse_field(parts.next())?,
        parent_birth: (parse_field(parts.next())?, parse_field(parts.next())?),
        checkout_birth: (parse_field(parts.next())?, parse_field(parts.next())?),
        witness: parse_witness(parts.next())?,
    };
    if parts.next().is_some() {
        return Err(Stop::Custody);
    }
    Ok(seal)
}

fn parse_witness(part: Option<&str>) -> Result<String, Stop> {
    let part = part.ok_or(Stop::Custody)?;
    if part.len() != 64 || !part.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Stop::Custody);
    }
    Ok(part.to_owned())
}

fn parse_field<T: std::str::FromStr>(part: Option<&str>) -> Result<T, Stop> {
    part.ok_or(Stop::Custody)?
        .parse()
        .map_err(|_| Stop::Custody)
}

fn read_seal(parent: &Path, checkout: &Path) -> Result<Vec<u8>, Stop> {
    let path = marker_path(parent, checkout, ".sim-land.seal")?;
    let fd = open(
        &path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| Stop::Custody)?;
    let opened = fstat(&fd).map_err(|_| Stop::Custody)?;
    let meta = fs::symlink_metadata(&path).map_err(|_| Stop::Custody)?;
    if meta.file_type().is_symlink()
        || !meta.is_file()
        || meta.uid() != creator_uid()?
        || meta.dev() != opened.st_dev
        || meta.ino() != opened.st_ino
    {
        return Err(Stop::Custody);
    }
    let mut file = File::from(fd);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Custody)?;
    Ok(bytes)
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
