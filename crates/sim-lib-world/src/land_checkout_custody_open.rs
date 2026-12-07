// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Kernel query for another open descriptor on one file.
//!
//! The query takes a write lease on the caller's open file description.
//! It does not change mode, names, or bytes, and it is not a directory
//! lock. A descriptor that stays open through the wait makes the query
//! fail, and the caller returns before it writes. A descriptor that
//! closes during the wait is not a second holder. A successful query
//! keeps the lease until this guard drops.
//!
//! The kernel can break that lease after the lease-break timeout when a
//! conflicting open is waiting. [`OpenGuard::held`] reads the lease back.
//! The lease is not a fence for bytes published by a later rename.
//!
//! `SIGIO` is ignored while any guard in this process is armed. The action
//! saved by the first guard is restored when the last guard drops.
//!
//! The lease refuses a descriptor that stays open. It is not the fence
//! for the published bytes. Those are written to an unnamed inode.

#[cfg(test)]
use std::cell::RefCell;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::sync::Mutex;
#[cfg(test)]
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use nix::sys::signal::{SaFlags, SigAction, SigHandler, SigSet, Signal, sigaction};

use super::super::Stop;

/// Holds one file lease. The process `SIGIO` action is shared by every guard.
pub(super) struct OpenGuard {
    fd: File,
    armed: bool,
}

struct SigioState {
    depth: usize,
    previous: SigAction,
}

static SIGIO: Mutex<Option<SigioState>> = Mutex::new(None);

impl OpenGuard {
    /// The kernel still holds this write lease.
    pub(super) fn held(&self) -> Result<(), Stop> {
        if !self.armed {
            return Err(Stop::Custody);
        }
        match get_lease(self.fd.as_raw_fd()) {
            Ok(mode) if mode == nix::libc::F_WRLCK => Ok(()),
            _ => Err(Stop::Custody),
        }
    }
}

impl Drop for OpenGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = set_lease(self.fd.as_raw_fd(), nix::libc::F_UNLCK);
            self.armed = false;
        }
        pop_sigio();
    }
}

/// How long another open may exist before the query refuses.
/// The kernel grants the lease only when this description is the only one.
const LEASE_WAIT: Duration = Duration::from_millis(100);

// The first transient open on this thread notifies one test, once.
#[cfg(test)]
thread_local! {
    pub(super) static TRANSIENT_NOTE: RefCell<Option<Sender<()>>> = const { RefCell::new(None) };
}

#[cfg(test)]
fn note_transient_open() {
    TRANSIENT_NOTE.with(|slot| {
        if let Some(sender) = slot.borrow_mut().take() {
            let _ = sender.send(());
        }
    });
}

/// Takes the query on `file`. The caller must already have closed every
/// other descriptor this process holds for that inode. An open that
/// closes during the wait is not a second holder. An open that is still
/// there at the end of the wait refuses the query.
pub(super) fn acquire(file: &File) -> Result<OpenGuard, Stop> {
    let owned = file.try_clone().map_err(|_| Stop::Custody)?;
    push_sigio()?;
    let deadline = Instant::now() + LEASE_WAIT;
    loop {
        match set_lease(owned.as_raw_fd(), nix::libc::F_WRLCK) {
            Ok(()) => {
                return Ok(OpenGuard {
                    fd: owned,
                    armed: true,
                });
            }
            Err(err) if transient_open(&err) && Instant::now() < deadline => {
                #[cfg(test)]
                note_transient_open();
                thread::sleep(Duration::from_millis(1));
            }
            Err(_) => {
                pop_sigio();
                return Err(Stop::Custody);
            }
        }
    }
}

/// `EAGAIN` is another open at this instant. `EINTR` is the same wait.
fn transient_open(err: &io::Error) -> bool {
    matches!(
        err.raw_os_error(),
        Some(nix::libc::EAGAIN) | Some(nix::libc::EINTR)
    )
}

fn push_sigio() -> Result<(), Stop> {
    let mut slot = SIGIO.lock().unwrap_or_else(|poison| poison.into_inner());
    if let Some(state) = slot.as_mut() {
        state.depth = state.depth.checked_add(1).ok_or(Stop::Bound)?;
        return Ok(());
    }
    let previous = ignore_sigio()?;
    *slot = Some(SigioState { depth: 1, previous });
    Ok(())
}

fn pop_sigio() {
    let mut slot = SIGIO.lock().unwrap_or_else(|poison| poison.into_inner());
    let Some(state) = slot.as_mut() else {
        return;
    };
    if state.depth > 1 {
        state.depth -= 1;
        return;
    }
    let previous = state.previous;
    // Restore before releasing the lock. A new guard that waits on this
    // mutex then saves the restored action, not the ignored one.
    restore_sigio(previous);
    *slot = None;
}

#[allow(unsafe_code)]
fn ignore_sigio() -> Result<SigAction, Stop> {
    let action = SigAction::new(SigHandler::SigIgn, SaFlags::empty(), SigSet::empty());
    // SAFETY: the installed action is ignore, so it has no handler body.
    // The returned action is restored by the guard or by the error path.
    unsafe { sigaction(Signal::SIGIO, &action) }.map_err(|_| Stop::Custody)
}

#[allow(unsafe_code)]
fn restore_sigio(previous: SigAction) {
    // SAFETY: `previous` is the action `sigaction` returned for this
    // process. Restoring it puts that action back. This does not call it.
    let _ = unsafe { sigaction(Signal::SIGIO, &previous) };
}

#[allow(unsafe_code)]
fn set_lease(fd: i32, arg: i32) -> io::Result<()> {
    // SAFETY: `fd` is an open descriptor this process owns. The command
    // is `F_SETLEASE` and the argument is a lease type, not a pointer.
    let rc = unsafe { nix::libc::fcntl(fd, nix::libc::F_SETLEASE, arg) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[allow(unsafe_code)]
fn get_lease(fd: i32) -> io::Result<i32> {
    // SAFETY: `fd` is an open descriptor this process owns. `F_GETLEASE`
    // returns the lease type and does not take a pointer.
    let rc = unsafe { nix::libc::fcntl(fd, nix::libc::F_GETLEASE, 0) };
    if rc == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(rc)
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::super::super::Stop;

    #[test]
    fn another_open_descriptor_is_refused_and_the_file_stays() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/lc07-open-query");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        fs::write(&path, b"A\nb\nc\n").unwrap();
        let before = fs::symlink_metadata(&path).unwrap();
        let file = File::options().read(true).write(true).open(&path).unwrap();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let held = path.clone();
        let handle = thread::spawn(move || {
            let extra = File::options().read(true).write(true).open(&held).unwrap();
            ready_tx.send(()).unwrap();
            let _ = release_rx.recv();
            drop(extra);
        });
        ready_rx.recv().unwrap();
        let refused = super::acquire(&file);
        assert!(matches!(refused, Err(Stop::Custody)));
        let after = fs::symlink_metadata(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"A\nb\nc\n");
        assert_eq!(after.mode(), before.mode());
        assert_eq!(after.mtime(), before.mtime());
        assert_eq!(after.mtime_nsec(), before.mtime_nsec());
        assert_eq!(after.ctime(), before.ctime());
        assert_eq!(after.ctime_nsec(), before.ctime_nsec());
        assert_eq!(after.ino(), before.ino());
        release_tx.send(()).unwrap();
        handle.join().unwrap();
        let held_lease = super::acquire(&file).expect("sole descriptor");
        assert!(held_lease.held().is_ok());
        super::set_lease(file.as_raw_fd(), nix::libc::F_UNLCK).expect("unlock");
        assert!(held_lease.held().is_err());
        drop(held_lease);
        let done = fs::symlink_metadata(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"A\nb\nc\n");
        assert_eq!(done.mode(), before.mode());
        assert_eq!(done.mtime(), before.mtime());
        assert_eq!(done.mtime_nsec(), before.mtime_nsec());
        assert_eq!(done.ctime(), before.ctime());
        assert_eq!(done.ctime_nsec(), before.ctime_nsec());
        assert_eq!(done.ino(), before.ino());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_descriptor_that_closes_during_the_wait_is_not_a_holder() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/lc07-open-wait");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        fs::write(&path, b"A\nb\nc\n").unwrap();
        let before = fs::symlink_metadata(&path).unwrap();
        let file = File::options().read(true).write(true).open(&path).unwrap();
        let extra = File::options().read(true).write(true).open(&path).unwrap();
        let (note_tx, note_rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            super::TRANSIENT_NOTE.with(|slot| {
                *slot.borrow_mut() = Some(note_tx);
            });
            let guard = super::acquire(&file);
            super::TRANSIENT_NOTE.with(|slot| {
                *slot.borrow_mut() = None;
            });
            guard
        });
        note_rx
            .recv_timeout(Duration::from_millis(500))
            .expect("transient open");
        drop(extra);
        let guard = handle.join().unwrap().expect("closed during the wait");
        assert!(guard.held().is_ok());
        drop(guard);
        let after = fs::symlink_metadata(&path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"A\nb\nc\n");
        assert_eq!(after.mode(), before.mode());
        assert_eq!(after.mtime(), before.mtime());
        assert_eq!(after.mtime_nsec(), before.mtime_nsec());
        assert_eq!(after.ctime(), before.ctime());
        assert_eq!(after.ctime_nsec(), before.ctime_nsec());
        assert_eq!(after.ino(), before.ino());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn overlapping_guards_restore_sigio_after_the_last_drop() {
        if std::env::var_os("SIM_WORLD_SIGIO_CHILD").is_none() {
            let name = "land::checkout::custody::open::tests::overlapping_guards_restore_sigio_after_the_last_drop";
            let output =
                std::process::Command::new(std::env::current_exe().expect("test executable"))
                    .args(["--exact", name, "--nocapture", "--test-threads=1"])
                    .env("SIM_WORLD_SIGIO_CHILD", "1")
                    .output()
                    .expect("sigio child");
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                output.status.success(),
                "sigio child failed\n{stdout}\n{stderr}"
            );
            return;
        }
        // SIG_IGN survives exec, so the child sets the default itself.
        set_sigio_default();
        assert_eq!(sigio_disposition(), nix::libc::SIG_DFL as usize);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/lc07-open-sigio");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let first_path = dir.join("a.txt");
        let second_path = dir.join("b.txt");
        fs::write(&first_path, b"A\nb\nc\n").unwrap();
        fs::write(&second_path, b"A\nb\nc\n").unwrap();
        let first_file = File::options()
            .read(true)
            .write(true)
            .open(&first_path)
            .unwrap();
        let second_file = File::options()
            .read(true)
            .write(true)
            .open(&second_path)
            .unwrap();
        let first = super::acquire(&first_file).expect("first lease");
        let second = super::acquire(&second_file).expect("second lease");
        assert_eq!(sigio_disposition(), nix::libc::SIG_IGN as usize);
        drop(first);
        assert_eq!(sigio_disposition(), nix::libc::SIG_IGN as usize);
        assert!(second.held().is_ok());
        drop(second);
        assert_eq!(sigio_disposition(), nix::libc::SIG_DFL as usize);
        let _ = fs::remove_dir_all(&dir);
    }

    #[allow(unsafe_code)]
    fn set_sigio_default() {
        let action = nix::sys::signal::SigAction::new(
            nix::sys::signal::SigHandler::SigDfl,
            nix::sys::signal::SaFlags::empty(),
            nix::sys::signal::SigSet::empty(),
        );
        // SAFETY: the installed action is the default disposition.
        // It has no handler body.
        unsafe { nix::sys::signal::sigaction(nix::sys::signal::Signal::SIGIO, &action) }
            .expect("default sigio");
    }

    #[allow(unsafe_code)]
    fn sigio_disposition() -> usize {
        let mut old = unsafe { std::mem::zeroed() };
        // SAFETY: a null new-action queries the current disposition and
        // does not change it. `old` is a valid `sigaction` slot.
        let rc = unsafe { nix::libc::sigaction(nix::libc::SIGIO, std::ptr::null(), &mut old) };
        assert_eq!(rc, 0);
        old.sa_sigaction as usize
    }
}
