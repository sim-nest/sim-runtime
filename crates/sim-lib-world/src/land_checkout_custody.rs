// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Freeze over one caller-selected directory.
//!
//! Exclusive access is decided before a mode change, a mount, or a content
//! write. A visible writable descriptor for a protected inode refuses the
//! call and leaves names, bytes, and permissions untouched. On a checkout
//! with no such descriptor, `fusermount3` opens `/dev/fuse` and returns that
//! descriptor on the `_FUSE_COMMFD` socket. While the freeze is mounted, a
//! path lookup at the caller directory fails with a read-only error. The
//! mount does not revoke a descriptor opened earlier. After it is up, write
//! permission is cleared on the protected files and directories and restored
//! after the unmount. The landing write uses the descriptor opened before
//! the mount. The bytes are read back from that descriptor. The gate is held
//! across every reply except `INIT`, and across the compare-and-swap. Drop
//! unmounts before it joins the server.

#[path = "land_checkout_custody_guard.rs"]
mod guard;

pub(super) fn git_directory(root: &Path) -> Result<(), super::Stop> {
    guard::git_directory(root)
}

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use rustix::io::{Errno, FdFlags};
use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SocketFlags, SocketType,
};

const HEADER: usize = 40;
const INIT: u32 = 26;
const DESTROY: u32 = 38;
const GETXATTR: u32 = 22;
const FORGET: u32 = 2;
const BATCH_FORGET: u32 = 15;
const INTERRUPT: u32 = 36;
const EROFS: i32 = 30;

pub(super) struct Freeze {
    path: PathBuf,
    gate: Arc<Mutex<()>>,
    thread: Option<JoinHandle<()>>,
}

pub(super) enum Decision {
    Landed(Vec<u8>),
    Already(Vec<u8>),
}

/// Publishes through the descriptor opened before the freeze.
///
/// `BeforeRevise` runs first, so a rename or a root swap is visible to the
/// decision. A name that no longer matches the pin is classified with no
/// mount and no mode change. Exclusive access is the next decision. Only a
/// checkout with no visible writable descriptor reaches the mount. The gate
/// covers the compare-and-swap. Modes stay cleared until the freeze has been
/// unmounted, and every return restores them.
pub(super) fn publish(seen: &super::Observed, postimage: &[u8]) -> Result<Decision, super::Stop> {
    let pin = seen.pin.as_ref().ok_or(super::Stop::Bound)?;
    super::fd::fire(&seen.root, super::fd::Interval::BeforeRevise);
    if !super::fd::names_pin(&seen.src, pin)? {
        return standing(&seen.src);
    }
    guard::establish(&seen.tree)?;
    guard::same_directory(&seen.tree, &seen.root)?;
    let mut writer = super::fd::open_writer(&seen.tree, pin)?;
    let frozen = match mount(&seen.root) {
        Ok(frozen) => frozen,
        Err(_) => return refuse_without_write(&seen.root, &mut writer),
    };
    sealed(frozen, &mut writer, seen, postimage)
}

fn sealed(
    frozen: Freeze,
    writer: &mut File,
    seen: &super::Observed,
    postimage: &[u8],
) -> Result<Decision, super::Stop> {
    let mut held = None;
    let result = (|| {
        let modes = {
            let _gate = frozen.hold();
            guard::tighten(&seen.tree, writer)?
        };
        held = Some(modes);
        let Some(modes) = held.as_ref() else {
            return Err(super::Stop::Bound);
        };
        guard::exclusive(modes)?;
        let _gate = frozen.hold();
        revise(writer, seen, postimage)
    })();
    drop(frozen);
    drop(held);
    result
}

fn refuse_without_write(root: &Path, writer: &mut File) -> Result<Decision, super::Stop> {
    if fs::symlink_metadata(root).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(super::Stop::Escape);
    }
    match read_file(writer) {
        Ok(bytes) if super::private_bytes(&bytes) => Err(super::Stop::Leak),
        Ok(_) => Err(super::Stop::Custody),
        Err(stop) => Err(stop),
    }
}

fn revise(
    writer: &mut File,
    seen: &super::Observed,
    postimage: &[u8],
) -> Result<Decision, super::Stop> {
    confirm_partial(&seen.src)?;
    if !super::fd::names_pin(&seen.src, writer)? {
        return standing(&seen.src);
    }
    let current = read_file(writer)?;
    if super::private_bytes(&current) {
        return Err(super::Stop::Leak);
    }
    if !matches!(super::fd::class_pin(writer)?, super::fd::PinClass::Single) {
        return Err(super::Stop::Alias);
    }
    confirm_rest(seen)?;
    if current == postimage {
        return Ok(Decision::Already(current));
    }
    if current != super::FOREIGN {
        return Err(super::Stop::Bound);
    }
    if !super::fd::names_pin(&seen.src, writer)? {
        return standing(&seen.src);
    }
    let read_back = match overwrite(writer, postimage) {
        Ok(bytes) => bytes,
        Err(stop) => {
            restore(writer, &current)?;
            return Err(stop);
        }
    };
    if let Err(stop) = committed(writer, seen, &read_back, postimage) {
        restore(writer, &current)?;
        return Err(stop);
    }
    Ok(Decision::Landed(read_back))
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

fn restore(file: &mut File, original: &[u8]) -> Result<(), super::Stop> {
    let back = overwrite(file, original)?;
    if back == original {
        Ok(())
    } else {
        Err(super::Stop::Bound)
    }
}

fn overwrite(file: &mut File, bytes: &[u8]) -> Result<Vec<u8>, super::Stop> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| super::Stop::Bound)?;
    if file.write_all(bytes).is_err() {
        return Err(super::Stop::Bound);
    }
    let len = u64::try_from(bytes.len()).map_err(|_| super::Stop::Bound)?;
    if file.set_len(len).is_err() {
        return Err(super::Stop::Bound);
    }
    read_file(file)
}

fn read_file(file: &mut File) -> Result<Vec<u8>, super::Stop> {
    file.seek(SeekFrom::Start(0))
        .map_err(|_| super::Stop::Bound)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|_| super::Stop::Bound)?;
    Ok(bytes)
}

pub(super) fn mount(path: &Path) -> io::Result<Freeze> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(io::Error::new(ErrorKind::InvalidInput, "not a directory"));
    }
    let fuse = open_fuse(path)?;
    let fd = Arc::new(File::from(fuse));
    let _ = rustix::io::fcntl_setfd(&fd, FdFlags::CLOEXEC);
    let gate = Arc::new(Mutex::new(()));
    let serving = Arc::clone(&gate);
    let reading = Arc::clone(&fd);
    let thread = std::thread::spawn(move || serve(reading, serving));
    Ok(Freeze {
        path: path.to_path_buf(),
        gate,
        thread: Some(thread),
    })
}

impl Freeze {
    pub(super) fn hold(&self) -> MutexGuard<'_, ()> {
        self.gate.lock().unwrap_or_else(|err| err.into_inner())
    }
}

impl Drop for Freeze {
    fn drop(&mut self) {
        let _ = Command::new("fusermount3")
            .args(["-u", "-z"])
            .arg(&self.path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn open_fuse(path: &Path) -> io::Result<OwnedFd> {
    let (child, parent) = rustix::net::socketpair(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::empty(),
        None,
    )
    .map_err(io_err)?;
    let _ = rustix::io::fcntl_setfd(&child, FdFlags::empty());
    let number = child.as_raw_fd();
    let mut command = Command::new("fusermount3");
    command
        .env("_FUSE_COMMFD", number.to_string())
        .args(["-o", "default_permissions", "--"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut process = command.spawn()?;
    drop(child);
    let fuse = recv_fuse(&parent).map_err(io_err);
    drop(parent);
    let status = process.wait()?;
    let fuse = fuse?;
    if !status.success() {
        return Err(io::Error::other("fusermount3 failed"));
    }
    let _ = rustix::io::fcntl_setfd(&fuse, FdFlags::CLOEXEC);
    Ok(fuse)
}

fn recv_fuse(socket: &OwnedFd) -> Result<OwnedFd, Errno> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let mut byte = [0u8; 1];
    let mut iov = [std::io::IoSliceMut::new(&mut byte)];
    let _ = rustix::net::recvmsg(socket, &mut iov, &mut control, RecvFlags::empty())?;
    for message in control.drain() {
        if let RecvAncillaryMessage::ScmRights(mut fds) = message
            && let Some(fd) = fds.next()
        {
            return Ok(fd);
        }
    }
    Err(Errno::IO)
}

fn serve(fd: Arc<File>, gate: Arc<Mutex<()>>) {
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match rustix::io::read(&fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Some(reply) = answer(&gate, &buf[..n])
                    && write_all(&fd, &reply).is_err()
                {
                    break;
                }
            }
            Err(Errno::INTR) => continue,
            Err(_) => break,
        }
    }
}

fn answer(gate: &Mutex<()>, request: &[u8]) -> Option<Vec<u8>> {
    if request.len() < HEADER {
        return None;
    }
    let len = u32_at(request, 0) as usize;
    let opcode = u32_at(request, 4);
    let unique = u64_at(request, 8);
    if len > request.len() || len < HEADER {
        return Some(fail(unique, Errno::IO));
    }
    if matches!(opcode, FORGET | BATCH_FORGET | INTERRUPT) {
        return None;
    }
    if opcode == INIT {
        let body = &request[HEADER..len];
        return Some(ok(unique, &init_out(body)));
    }
    let _held = gate.lock().unwrap_or_else(|err| err.into_inner());
    Some(if opcode == DESTROY {
        ok(unique, &[])
    } else if opcode == GETXATTR {
        fail(unique, Errno::NOSYS)
    } else {
        coded(unique, -EROFS)
    })
}

fn init_out(body: &[u8]) -> Vec<u8> {
    let minor = if body.len() >= 8 {
        u32_at(body, 4).min(45)
    } else {
        45
    };
    let mut out = vec![0u8; 64];
    put_u32(&mut out, 0, 7);
    put_u32(&mut out, 4, minor);
    put_u32(&mut out, 8, 131_072);
    put_u32(&mut out, 12, (1 << 3) | (1 << 5) | (1 << 6));
    out[16..18].copy_from_slice(&16u16.to_le_bytes());
    out[18..20].copy_from_slice(&12u16.to_le_bytes());
    put_u32(&mut out, 20, 131_072);
    put_u32(&mut out, 24, 1);
    out[28..30].copy_from_slice(&32u16.to_le_bytes());
    out
}

fn ok(unique: u64, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + body.len());
    put_u32_vec(&mut out, (16 + body.len()) as u32);
    put_i32_vec(&mut out, 0);
    put_u64_vec(&mut out, unique);
    out.extend_from_slice(body);
    out
}

fn fail(unique: u64, err: Errno) -> Vec<u8> {
    coded(unique, -err.raw_os_error())
}

fn coded(unique: u64, error: i32) -> Vec<u8> {
    let mut out = Vec::with_capacity(16);
    put_u32_vec(&mut out, 16);
    put_i32_vec(&mut out, error);
    put_u64_vec(&mut out, unique);
    out
}

fn write_all(fd: &File, mut bytes: &[u8]) -> Result<(), Errno> {
    while !bytes.is_empty() {
        let wrote = rustix::io::write(fd, bytes)?;
        if wrote == 0 {
            return Err(Errno::IO);
        }
        bytes = &bytes[wrote..];
    }
    Ok(())
}

fn io_err(err: Errno) -> io::Error {
    io::Error::from_raw_os_error(err.raw_os_error())
}

fn u32_at(buf: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(buf[at..at + 4].try_into().unwrap_or([0, 0, 0, 0]))
}

fn u64_at(buf: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(buf[at..at + 8].try_into().unwrap_or([0; 8]))
}

fn put_u32(buf: &mut [u8], at: usize, value: u32) {
    buf[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u32_vec(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_u64_vec(buf: &mut Vec<u8>, value: u64) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_i32_vec(buf: &mut Vec<u8>, value: i32) {
    buf.extend_from_slice(&value.to_le_bytes());
}
