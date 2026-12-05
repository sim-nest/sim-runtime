// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Single-writer checkout session.
//!
//! The session is an in-memory filesystem mounted at the caller-selected
//! path. `fusermount3` opens `/dev/fuse` and sends that descriptor back on
//! the `_FUSE_COMMFD` socket. This process is the only writer: every
//! filesystem operation and the postimage replacement take the same lock.
//! The replacement does not call back into the filesystem, because the
//! serving thread needs that lock to answer. Open files bypass the page
//! cache, so a replacement is visible to the next read. A path that is not
//! one of these sessions has no exclusive writer.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

use rustix::io::{Errno, FdFlags};
use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SocketFlags, SocketType,
};

use super::Stop;

#[path = "land_checkout_custody_fs.rs"]
mod tree;

use tree::Tree;

fn sessions() -> &'static Mutex<HashMap<PathBuf, Arc<Mutex<Tree>>>> {
    static SESSIONS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<Tree>>>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) struct Mount {
    path: PathBuf,
    thread: Option<JoinHandle<()>>,
}

pub(super) fn session(root: &Path) -> bool {
    let Ok(path) = fs::canonicalize(root) else {
        return false;
    };
    sessions()
        .lock()
        .ok()
        .is_some_and(|map| map.contains_key(&path))
}

pub(super) fn replace(root: &Path, original: &[u8], next: &[u8]) -> Result<(), Stop> {
    let path = fs::canonicalize(root).map_err(|_| Stop::Bound)?;
    let tree = {
        let map = sessions().lock().map_err(|_| Stop::Bound)?;
        map.get(&path).cloned().ok_or(Stop::Bound)?
    };
    let mut tree = tree.lock().map_err(|_| Stop::Bound)?;
    let bytes = tree.read_file(b"src/a.txt").map_err(|_| Stop::Bound)?;
    if super::private_bytes(&bytes) {
        return Err(Stop::Leak);
    }
    if bytes != original {
        return Err(Stop::Bound);
    }
    tree.write_file(b"src/a.txt", next).map_err(|_| Stop::Bound)
}

pub(super) fn mount(path: &Path) -> io::Result<Mount> {
    if path.read_dir()?.next().is_some() {
        return Err(io::Error::new(
            ErrorKind::AlreadyExists,
            "mountpoint is not empty",
        ));
    }
    let key = fs::canonicalize(path)?;
    let meta = fs::metadata("/proc/self")?;
    let tree = Arc::new(Mutex::new(Tree::new(meta.uid(), meta.gid())));
    let fuse = open_fuse(&key)?;
    let fd = Arc::new(File::from(fuse));
    let _ = rustix::io::fcntl_setfd(&*fd, FdFlags::CLOEXEC);
    let serving = Arc::clone(&tree);
    let reading = Arc::clone(&fd);
    let thread = std::thread::spawn(move || serve(reading, serving));
    sessions()
        .lock()
        .map_err(|err| io::Error::other(err.to_string()))?
        .insert(key.clone(), tree);
    Ok(Mount {
        path: key,
        thread: Some(thread),
    })
}

impl Drop for Mount {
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
        if let Ok(mut map) = sessions().lock() {
            map.remove(&self.path);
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

fn serve(fd: Arc<File>, tree: Arc<Mutex<Tree>>) {
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match rustix::io::read(&fd, &mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Some(reply) = tree::dispatch(&tree, &buf[..n])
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
