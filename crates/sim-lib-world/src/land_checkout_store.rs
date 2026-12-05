// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Byte store for one pinned checkout name.
//!
//! The store stats `a.txt` before any read-write open. A different inode is
//! classified and left in place. The open, when the name still matches, is
//! nonblocking. The last name check is immediately before the byte write. A
//! stat or name-check error after the write restores the prior bytes. A
//! rename during the write itself can still expose the plan through the old
//! inode until that later check restores the prior bytes. The advisory lock
//! is not a compare-and-swap, and a rename does not take it. The holder scan
//! does not see another process. A descriptor opened after the scan can
//! still write.

#![cfg_attr(not(test), allow(dead_code))]

#[cfg(test)]
use std::cell::Cell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use rustix::fs::{AtFlags, FileType, FlockOperation, OFlags, flock, fstat, statat};
use rustix::io::Errno;

use super::{Interval, Src, Stop, Target, class_target, fire, open_named, stop_io};

#[cfg(test)]
thread_local! {
    static FAIL_AFTER_FSTAT: Cell<bool> = const { Cell::new(false) };
    static FAIL_ENTRY_NAMES: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
pub(super) fn clear_failures() {
    FAIL_AFTER_FSTAT.with(|slot| slot.set(false));
    FAIL_ENTRY_NAMES.with(|slot| slot.set(false));
}

#[cfg(test)]
pub(super) fn arm_fstat_failure() {
    FAIL_AFTER_FSTAT.with(|slot| slot.set(true));
}

#[cfg(test)]
pub(super) fn arm_entry_names_failure() {
    FAIL_ENTRY_NAMES.with(|slot| slot.set(true));
}

pub(super) fn write_observed(
    src: &Src,
    pin: &File,
    original: &[u8],
    plan: &[u8],
    root: &Path,
) -> Result<(), Stop> {
    let gate = fstat(pin).map_err(stop_io)?;
    if !FileType::from_raw_mode(gate.st_mode).is_file() {
        return Err(Stop::Bound);
    }
    if !super::names_pin(src, pin)? {
        return classified(src);
    }
    let mut file = open_named(&src.fd, super::TARGET, OFlags::RDWR | OFlags::NONBLOCK)?;
    let opened = fstat(&file).map_err(stop_io)?;
    if opened.st_dev != gate.st_dev || opened.st_ino != gate.st_ino {
        return classified(src);
    }
    flock(&file, FlockOperation::LockExclusive).map_err(stop_io)?;
    fire(root, Interval::BeforeClass);
    decide_or_classify(src, &mut file, &gate, original)?;
    fire(root, Interval::BeforeStore);
    let decision = decide_or_classify(src, &mut file, &gate, original)?;
    fire(root, Interval::AfterRead);
    if super::scan::other_holder(&file, pin)? {
        return Err(Stop::Leak);
    }
    match entry_names(src, &file) {
        Ok(true) => {}
        Ok(false) => return classified(src),
        Err(stop) => return Err(stop),
    }
    if store_plan(&mut file, plan).is_err() {
        leave_prior(&mut file, &decision)?;
        return Err(Stop::Bound);
    }
    fire(root, Interval::AfterStore);
    let after = match fstat_after_store(&file) {
        Ok(stat) => stat,
        Err(_) => {
            return match leave_prior(&mut file, &decision) {
                Ok(()) => Err(Stop::RolledBack),
                Err(stop) => Err(stop),
            };
        }
    };
    if after.st_dev != gate.st_dev || after.st_ino != gate.st_ino {
        leave_prior(&mut file, &decision)?;
        return Err(Stop::Bound);
    }
    let names = match entry_names(src, &file) {
        Ok(same) => same,
        Err(_) => {
            return match leave_prior(&mut file, &decision) {
                Ok(()) => Err(Stop::RolledBack),
                Err(stop) => Err(stop),
            };
        }
    };
    if !names || after.st_nlink == 0 {
        leave_prior(&mut file, &decision)?;
        return Err(match classify_unlinked(src) {
            Err(stop) => stop,
            Ok(_) => Stop::Bound,
        });
    }
    if after.st_nlink != 1 {
        leave_prior(&mut file, &decision)?;
        return Err(Stop::Alias);
    }
    if confirmed(&mut file, plan).is_err() {
        leave_prior(&mut file, &decision)?;
        return Err(Stop::Bound);
    }
    Ok(())
}

fn classified(src: &Src) -> Result<(), Stop> {
    match classify_unlinked(src) {
        Err(stop) => Err(stop),
        Ok(_) => Err(Stop::Bound),
    }
}

fn decide_or_classify(
    src: &Src,
    file: &mut File,
    gate: &rustix::fs::Stat,
    original: &[u8],
) -> Result<Vec<u8>, Stop> {
    if !entry_names(src, file)? {
        return classify_unlinked(src);
    }
    match decide_target(file, gate, original) {
        Err(Stop::Unlinked) => classify_unlinked(src),
        other => other,
    }
}

fn entry_names(src: &Src, file: &File) -> Result<bool, Stop> {
    #[cfg(test)]
    if FAIL_ENTRY_NAMES.with(|slot| slot.replace(false)) {
        return Err(Stop::Bound);
    }
    let live = fstat(file).map_err(stop_io)?;
    match statat(&src.fd, super::TARGET, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(named) => Ok(named.st_dev == live.st_dev && named.st_ino == live.st_ino),
        Err(Errno::NOENT) => Ok(false),
        Err(err) => Err(stop_io(err)),
    }
}

fn classify_unlinked(src: &Src) -> Result<Vec<u8>, Stop> {
    match class_target(src) {
        Ok(Target::File { bytes, .. }) if super::super::private_bytes(&bytes) => Err(Stop::Leak),
        Ok(Target::File { .. }) => Err(Stop::Bound),
        Ok(Target::Alias(_)) => Err(Stop::Alias),
        Err(stop) => Err(stop),
    }
}

fn decide_target(
    file: &mut File,
    gate: &rustix::fs::Stat,
    original: &[u8],
) -> Result<Vec<u8>, Stop> {
    let stat = fstat(&*file).map_err(stop_io)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(Stop::Bound);
    }
    if stat.st_nlink == 0 {
        return Err(Stop::Unlinked);
    }
    if stat.st_nlink != 1 {
        return Err(Stop::Alias);
    }
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| Stop::Bound)?;
    let again = fstat(&*file).map_err(stop_io)?;
    if !FileType::from_raw_mode(again.st_mode).is_file() {
        return Err(Stop::Bound);
    }
    if again.st_nlink == 0 {
        return Err(Stop::Unlinked);
    }
    if again.st_nlink != 1 {
        return Err(Stop::Alias);
    }
    if again.st_dev != stat.st_dev || again.st_ino != stat.st_ino {
        return Err(Stop::Bound);
    }
    let same = again.st_dev == gate.st_dev && again.st_ino == gate.st_ino;
    if !same {
        if super::super::private_bytes(&bytes) {
            return Err(Stop::Leak);
        }
        return Err(Stop::Bound);
    }
    if super::super::private_bytes(&bytes) {
        return Err(Stop::Leak);
    }
    if bytes.as_slice() != original {
        return Err(Stop::Bound);
    }
    Ok(bytes)
}

fn fstat_after_store(file: &File) -> Result<rustix::fs::Stat, Errno> {
    #[cfg(test)]
    if FAIL_AFTER_FSTAT.with(|slot| slot.replace(false)) {
        return Err(Errno::IO);
    }
    fstat(file)
}

fn store_plan(file: &mut File, plan: &[u8]) -> Result<(), Stop> {
    let len = u64::try_from(plan.len()).map_err(|_| Stop::Bound)?;
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    file.write_all(plan).map_err(|_| Stop::Bound)?;
    file.set_len(len).map_err(|_| Stop::Bound)?;
    Ok(())
}

fn confirmed(file: &mut File, plan: &[u8]) -> Result<(), Stop> {
    file.seek(SeekFrom::Start(0)).map_err(|_| Stop::Bound)?;
    let mut wrote = Vec::new();
    file.read_to_end(&mut wrote).map_err(|_| Stop::Bound)?;
    if wrote.as_slice() == plan {
        Ok(())
    } else {
        Err(Stop::Bound)
    }
}

fn leave_prior(file: &mut File, prior: &[u8]) -> Result<(), Stop> {
    let len = u64::try_from(prior.len()).map_err(|_| Stop::Bound)?;
    if file.seek(SeekFrom::Start(0)).is_err()
        || file.write_all(prior).is_err()
        || file.set_len(len).is_err()
        || confirmed(file, prior).is_err()
    {
        return Err(Stop::Bound);
    }
    Ok(())
}
