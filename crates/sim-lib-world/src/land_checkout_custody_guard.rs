// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exclusive access, then the write-permission hold.
//!
//! `establish` records the protected inodes and looks for a writable
//! descriptor before any mode change, mount, or content write. A visible
//! writer refuses the call. Names, bytes, and permissions stay as they were.
//! This process fails closed when its own descriptor table cannot be read.
//! A descriptor this process cannot see is not a visible writer. A descriptor
//! table owned by another user is skipped. After that decision, the hold
//! clears write bits for the update and restores the exact modes on every
//! return. The publication descriptors are the only writable exception.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, fchmod, fstat, open, statat};
use rustix::io::Errno;

use super::super::Stop;
use super::super::fd::{self, Root};

const REQUIRED_DIRS: &[&str] = &["src", ".git", ".git/refs", ".git/refs/heads"];
const OPTIONAL_DIRS: &[&str] = &["generated"];
const OPTIONAL_FILES: &[&str] = &[
    "dirt.txt",
    "generated/out.txt",
    "src/.land-partial",
    ".git/packed-refs",
];

struct Kept {
    fd: File,
    mode: u32,
    dev: u64,
    ino: u64,
}

pub(super) struct Hold {
    kept: Vec<Kept>,
    own: Vec<i32>,
    pid: String,
}

impl Drop for Hold {
    fn drop(&mut self) {
        for item in &self.kept {
            let _ = fchmod(&item.fd, Mode::from_raw_mode(item.mode));
        }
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

/// Refuses a visible writable descriptor before the caller mutates anything.
pub(super) fn establish(root: &Root) -> Result<(), Stop> {
    let watched = census(root)?;
    let pid = std::process::id().to_string();
    scan_all(&watched, &[], &pid)
}

pub(super) fn tighten(root: &Root, writer: &File) -> Result<Hold, Stop> {
    let mut hold = Hold {
        kept: Vec::new(),
        own: Vec::new(),
        pid: std::process::id().to_string(),
    };
    keep_clone(fd::root_fd(root), &mut hold)?;
    keep_writer(writer, &mut hold)?;
    for rel in REQUIRED_DIRS {
        keep_open(root, rel, true, true, &mut hold)?;
    }
    for rel in OPTIONAL_DIRS {
        keep_open(root, rel, true, false, &mut hold)?;
    }
    keep_open(root, ".git/HEAD", false, true, &mut hold)?;
    for rel in OPTIONAL_FILES {
        keep_open(root, rel, false, false, &mut hold)?;
    }
    keep_loose(root, &mut hold)?;
    Ok(hold)
}

pub(super) fn exclusive(held: &Hold) -> Result<(), Stop> {
    let watched: Vec<(u64, u64)> = held.kept.iter().map(|item| (item.dev, item.ino)).collect();
    scan_all(&watched, &held.own, &held.pid)
}

fn census(root: &Root) -> Result<Vec<(u64, u64)>, Stop> {
    let mut watched = Vec::new();
    note_fd(fd::root_fd(root), &mut watched)?;
    note_open(root, "src/a.txt", false, true, &mut watched)?;
    for rel in REQUIRED_DIRS {
        note_open(root, rel, true, true, &mut watched)?;
    }
    for rel in OPTIONAL_DIRS {
        note_open(root, rel, true, false, &mut watched)?;
    }
    note_open(root, ".git/HEAD", false, true, &mut watched)?;
    for rel in OPTIONAL_FILES {
        note_open(root, rel, false, false, &mut watched)?;
    }
    note_loose(root, &mut watched)?;
    Ok(watched)
}

fn note_fd(fd: impl AsFd, watched: &mut Vec<(u64, u64)>) -> Result<(), Stop> {
    let stat = fstat(fd).map_err(|_| Stop::Bound)?;
    watched.push((stat.st_dev, stat.st_ino));
    Ok(())
}

fn note_open(
    root: &Root,
    rel: &str,
    dir: bool,
    required: bool,
    watched: &mut Vec<(u64, u64)>,
) -> Result<(), Stop> {
    let mut flags = OFlags::RDONLY | OFlags::NONBLOCK;
    if dir {
        flags |= OFlags::DIRECTORY;
    }
    match fd::open_from(root, rel, flags)? {
        Some(fd) => note_fd(&fd, watched),
        None if required => Err(Stop::Bound),
        None => Ok(()),
    }
}

fn note_loose(root: &Root, watched: &mut Vec<(u64, u64)>) -> Result<(), Stop> {
    let bytes = match fd::read_rel(root, ".git/HEAD", &[])? {
        fd::Rel::Bytes(bytes) => bytes,
        fd::Rel::Missing | fd::Rel::Skipped => return Err(Stop::Bound),
    };
    let text = String::from_utf8(bytes).map_err(|_| Stop::Bound)?;
    let Some(rest) = text.trim().strip_prefix("ref: ") else {
        return Ok(());
    };
    if !rest.starts_with("refs/")
        || rest
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(Stop::Bound);
    }
    note_open(root, &format!(".git/{rest}"), false, false, watched)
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

fn keep_writer(writer: &File, hold: &mut Hold) -> Result<(), Stop> {
    hold.own.push(writer.as_raw_fd());
    let fd = writer.try_clone().map_err(|_| Stop::Bound)?;
    chmod_kept(fd, hold)
}

fn keep_clone(fd: &std::os::fd::OwnedFd, hold: &mut Hold) -> Result<(), Stop> {
    let fd = fd.try_clone().map_err(|_| Stop::Bound)?;
    chmod_kept(File::from(fd), hold)
}

fn keep_open(
    root: &Root,
    rel: &str,
    dir: bool,
    required: bool,
    hold: &mut Hold,
) -> Result<(), Stop> {
    let mut flags = OFlags::RDONLY | OFlags::NONBLOCK;
    if dir {
        flags |= OFlags::DIRECTORY;
    }
    match fd::open_from(root, rel, flags)? {
        Some(fd) => chmod_kept(fd, hold),
        None if required => Err(Stop::Bound),
        None => Ok(()),
    }
}

fn keep_loose(root: &Root, hold: &mut Hold) -> Result<(), Stop> {
    let bytes = match fd::read_rel(root, ".git/HEAD", &[])? {
        fd::Rel::Bytes(bytes) => bytes,
        fd::Rel::Missing | fd::Rel::Skipped => return Err(Stop::Bound),
    };
    let text = String::from_utf8(bytes).map_err(|_| Stop::Bound)?;
    let Some(rest) = text.trim().strip_prefix("ref: ") else {
        return Ok(());
    };
    if !rest.starts_with("refs/")
        || rest
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(Stop::Bound);
    }
    keep_open(root, &format!(".git/{rest}"), false, false, hold)
}

fn chmod_kept(fd: File, hold: &mut Hold) -> Result<(), Stop> {
    hold.own.push(fd.as_raw_fd());
    let stat = fstat(&fd).map_err(|_| Stop::Bound)?;
    let mode = stat.st_mode & 0o7777;
    fchmod(&fd, Mode::from_raw_mode(mode & !0o222)).map_err(|_| Stop::Bound)?;
    hold.kept.push(Kept {
        fd,
        mode,
        dev: stat.st_dev,
        ino: stat.st_ino,
    });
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
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(_) if mine => return Err(Stop::Custody),
        Err(_) => return Ok(()),
    };
    if meta.uid() != me {
        return Ok(());
    }
    let entries = match fs::read_dir(format!("/proc/{pid}/fd")) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(_) => return hidden_table(pid, mine, me),
    };
    let mut numbers = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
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
/// table, including one owned by root, is not a visible writer.
fn hidden_table(pid: &str, mine: bool, me: u32) -> Result<(), Stop> {
    if mine {
        return Err(Stop::Custody);
    }
    match fs::metadata(format!("/proc/{pid}/fd")) {
        Ok(meta) if meta.uid() != me => Ok(()),
        Ok(_) => Err(Stop::Custody),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Ok(()),
    }
}

fn holder(pid: &str, number: i32, mine: bool) -> Result<Option<rustix::fs::Stat>, Stop> {
    let path = format!("/proc/{pid}/fd/{number}");
    match open(path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty()) {
        Ok(fd) => Ok(Some(fstat(&fd).map_err(|_| Stop::Custody)?)),
        Err(Errno::NOENT) => Ok(None),
        Err(_) if mine => Err(Stop::Custody),
        Err(_) => Ok(None),
    }
}

fn writable(pid: &str, number: i32, mine: bool) -> Result<bool, Stop> {
    let path = format!("/proc/{pid}/fdinfo/{number}");
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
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
