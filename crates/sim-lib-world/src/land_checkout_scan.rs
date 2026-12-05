// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Descriptor scan for one checkout store.
//!
//! The scan lists this process's descriptors. A missing listing, an
//! unreadable entry, or an unreadable flag word stops the store. An identity
//! lookup that fails for a reason other than a missing descriptor number also
//! stops the store. A missing number is closed, so it cannot write. An open
//! descriptor is identified with `fstat` after `O_PATH`, including an
//! unlinked inode.

#![cfg_attr(not(test), allow(dead_code))]

use std::fs::{self, File};
use std::os::fd::AsRawFd;

use rustix::fs::{Mode, OFlags, fstat, open};
use rustix::io::Errno;

use super::Stop;

#[cfg(test)]
use std::cell::Cell;

#[cfg(test)]
thread_local! {
    static FAIL_HOLDER_DIR: Cell<bool> = const { Cell::new(false) };
    static FAIL_HOLDER_ENTRY: Cell<bool> = const { Cell::new(false) };
    static FAIL_HOLDER_STAT: Cell<bool> = const { Cell::new(false) };
    static FAIL_FDINFO: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
pub(super) fn clear_failures() {
    FAIL_HOLDER_DIR.with(|slot| slot.set(false));
    FAIL_HOLDER_ENTRY.with(|slot| slot.set(false));
    FAIL_HOLDER_STAT.with(|slot| slot.set(false));
    FAIL_FDINFO.with(|slot| slot.set(false));
}

#[cfg(test)]
pub(crate) fn arm_holder_dir_failure() {
    FAIL_HOLDER_DIR.with(|slot| slot.set(true));
}

#[cfg(test)]
pub(crate) fn arm_holder_entry_failure() {
    FAIL_HOLDER_ENTRY.with(|slot| slot.set(true));
}

#[cfg(test)]
pub(crate) fn arm_holder_stat_failure() {
    FAIL_HOLDER_STAT.with(|slot| slot.set(true));
}

#[cfg(test)]
pub(crate) fn arm_fdinfo_failure() {
    FAIL_FDINFO.with(|slot| slot.set(true));
}

pub(crate) fn other_holder(file: &File, pin: &File) -> Result<bool, Stop> {
    let gate = fstat(file).map_err(super::stop_io)?;
    let own = file.as_raw_fd();
    let pinned = pin.as_raw_fd();
    let entries = fs::read_dir(holder_dir()).map_err(|_| Stop::Bound)?;
    let mut numbers = Vec::new();
    for entry in entries {
        #[cfg(test)]
        if FAIL_HOLDER_ENTRY.with(|slot| slot.replace(false)) {
            return Err(Stop::Bound);
        }
        let name = entry.map_err(|_| Stop::Bound)?.file_name();
        let text = name.to_str().ok_or(Stop::Bound)?;
        numbers.push(text.parse::<i32>().map_err(|_| Stop::Bound)?);
    }
    for number in numbers {
        if number == own || number == pinned {
            continue;
        }
        let Some(stat) = holder_stat(number)? else {
            continue;
        };
        if stat.st_dev == gate.st_dev && stat.st_ino == gate.st_ino && writable(number)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn writable(number: i32) -> Result<bool, Stop> {
    let text = fs::read_to_string(fdinfo_path(number)).map_err(|_| Stop::Bound)?;
    let line = text
        .lines()
        .find(|line| line.starts_with("flags:"))
        .ok_or(Stop::Bound)?;
    let flags = u32::from_str_radix(line.trim_start_matches("flags:").trim(), 8)
        .map_err(|_| Stop::Bound)?;
    let access = flags & 0o3;
    Ok(access == 1 || access == 2)
}

fn fdinfo_path(number: i32) -> String {
    #[cfg(test)]
    if FAIL_FDINFO.with(|slot| slot.replace(false)) {
        return format!("/proc/self/fdinfo-missing/{number}");
    }
    format!("/proc/self/fdinfo/{number}")
}

fn holder_stat(number: i32) -> Result<Option<rustix::fs::Stat>, Stop> {
    #[cfg(test)]
    if FAIL_HOLDER_STAT.with(|slot| slot.replace(false)) {
        return Err(Stop::Bound);
    }
    let path = format!("/proc/self/fd/{number}");
    match open(path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty()) {
        Ok(fd) => Ok(Some(fstat(&fd).map_err(super::stop_io)?)),
        Err(Errno::NOENT) => Ok(None),
        Err(_) => Err(Stop::Bound),
    }
}

fn holder_dir() -> &'static str {
    #[cfg(test)]
    if FAIL_HOLDER_DIR.with(|slot| slot.replace(false)) {
        return "/proc/self/fd-missing";
    }
    "/proc/self/fd"
}
