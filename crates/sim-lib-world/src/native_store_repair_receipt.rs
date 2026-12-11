// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Confirmation on the durable inode for an admitted repair id.

use std::fs::File;

use super::Record;

use crate::converge::caller_journal::Observation;
use rustix::fs::{Mode, OFlags, fstat, openat};
use rustix::io::Errno;

/// A named done record must survive this caller's own sync of the inode it read.
pub(super) fn settled(dir: &File, kind: &str, case: &str) -> bool {
    let name = super::record_name(kind, case);
    let record = match super::open_record_file(dir, &name) {
        Ok(file) => file,
        Err(Errno::NOENT) if kind != "deliver" => return super::hold::hold_absent(dir, kind, case),
        Err(_) => return false,
    };
    if !fstat(&record).is_ok_and(|stat| super::super::private_file(&stat)) {
        return false;
    }
    let Some(body) = super::read_limited(&record, 32) else {
        return false;
    };
    if !matches!(parse_record(&body), Record::Done(_)) || !super::hold::hold_absent(dir, kind, case)
    {
        return false;
    }

    let sync_fd = &record;
    #[cfg(test)]
    let path_fd = test_path_fd(dir, &name, "SIM_WORLD_NATIVE_READER_RECEIPT_PATH_FD");
    #[cfg(test)]
    let sync_fd = path_fd.as_ref().unwrap_or(sync_fd);
    super::super::sync_file(sync_fd)
        && super::same_name(dir, &name, &record)
        && super::hold::hold_absent(dir, kind, case)
}

/// Remove and sync the matching hold while the durable canonical inode is open.
pub(super) fn finish_first(
    dir: &File,
    kind: &str,
    case: &str,
    id: u64,
    call: &crate::converge::caller_journal::Operation<'_>,
    publication: &Observation,
) -> bool {
    let name = super::record_name(kind, case);
    let Ok(fd) = super::hold::open_named(dir, &name) else {
        return false;
    };
    let open = File::from(fd);
    let pending = format!("open {id}\n");
    if super::hold::split_open(dir, kind, case) {
        return collapse_split_open(dir, kind, case, id, &|| call.still_selects(publication));
    }
    if super::read_limited(&open, 32).as_deref() != Some(pending.as_bytes())
        || !super::same_name(dir, &name, &open)
        || super::hold::foreign_hold(dir, kind, case)
    {
        return false;
    }
    #[cfg(test)]
    let hold_fd = test_directory(dir, "SIM_WORLD_NATIVE_FIRST_HOLD_PATH_FD");
    #[cfg(test)]
    let hold_dir = hold_fd.as_ref().unwrap_or(dir);
    #[cfg(not(test))]
    let hold_dir = dir;
    if !super::hold::hold_absent(hold_dir, kind, case)
        && !super::super::unlink_if_same(hold_dir, &format!("{name}.hold"), &open)
    {
        return false;
    }
    if !super::super::sync_directory(hold_dir)
        || !fstat(&open).is_ok_and(|stat| super::super::private_file(&stat))
    {
        return false;
    }

    if !finish_record(dir, &name, &open, id, || call.still_selects(publication)) {
        return false;
    }
    true
}

/// Change only the four-byte state word on the existing, directory-synced inode.
/// A full data-synchronous write confirms receipt contents without another rename.
pub(super) fn finish_record(
    dir: &File,
    name: &str,
    open: &File,
    id: u64,
    still_selected: impl Fn() -> bool,
) -> bool {
    use rustix::io::pwrite;

    let done = format!("done {id}\n");
    let pending = format!("open {id}\n");
    let access = OFlags::RDWR;
    #[cfg(test)]
    let access = if std::env::var_os("SIM_WORLD_NATIVE_READONLY_FINISH_FD").is_some()
        || super::done_sync_blocked(&done)
    {
        OFlags::RDONLY
    } else {
        access
    };
    let Ok(fd) = openat(
        dir,
        name,
        access | OFlags::DSYNC | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let record = File::from(fd);
    if !super::same_name(dir, name, open)
        || !super::same_name(dir, name, &record)
        || !fstat(&record).is_ok_and(|s| super::super::private_file(&s))
        || super::read_limited(&record, 32).as_deref() != Some(pending.as_bytes())
        || !still_selected()
    {
        return false;
    }
    let written = pwrite(&record, b"done", 0);
    #[cfg(test)]
    let written = if std::env::var_os("SIM_WORLD_NATIVE_LOSE_RECEIPT_WRITE_ACK").is_some() {
        Err(Errno::IO)
    } else {
        written
    };
    let selected_inode = || super::same_name(dir, name, &record) && still_selected();
    if matches!(written, Ok(4)) {
        return selected_inode();
    }
    let body = super::read_limited(&record, 32);
    if body.as_deref() == Some(pending.as_bytes()) {
        return false;
    }
    let recovery_fd = &record;
    #[cfg(test)]
    let path_fd = test_path_fd(dir, name, "SIM_WORLD_NATIVE_RECEIPT_RECOVERY_PATH_FD");
    #[cfg(test)]
    let recovery_fd = path_fd.as_ref().unwrap_or(recovery_fd);
    if !selected_inode() {
        return false;
    }
    if body.as_deref() == Some(done.as_bytes()) && super::super::sync_file(recovery_fd) {
        return selected_inode();
    }

    // Both a proved restoration and an unresolved write return a gap. Leave
    // either result in place for the next caller to verify.
    let _restored = matches!(pwrite(recovery_fd, b"open", 0), Ok(4))
        && super::read_limited(&record, 32).as_deref() == Some(pending.as_bytes());
    false
}

/// Collapse two durable `open N` names for this attempt.
///
/// Sync the public inode, unlink the hold, sync the directory, then
/// finish on that same public inode. A failed unlink leaves both names.
/// A foreign hold is not renamed onto the public name and is not finished.
pub(super) fn collapse_split_open(
    dir: &File,
    kind: &str,
    case: &str,
    id: u64,
    selected: &dyn Fn() -> bool,
) -> bool {
    let name = super::record_name(kind, case);
    let pending = format!("open {id}\n");
    if !super::hold::split_open(dir, kind, case) {
        return false;
    }
    let Ok(fd) = super::hold::open_named(dir, &name) else {
        return false;
    };
    let open = File::from(fd);
    if super::read_limited(&open, 32).as_deref() != Some(pending.as_bytes())
        || !super::same_name(dir, &name, &open)
        || !super::super::sync_file(&open)
    {
        return false;
    }
    let hold = format!("{name}.hold");
    #[cfg(test)]
    let path_fd = test_directory(dir, "SIM_WORLD_NATIVE_RELEASE_PATH_FD");
    #[cfg(test)]
    let release = path_fd.as_ref().unwrap_or(dir);
    #[cfg(not(test))]
    let release = dir;
    if !super::hold::unlink_hold(release, &hold) || !super::super::sync_directory(release) {
        return false;
    }
    finish_record(dir, &name, &open, id, selected)
}

#[cfg(test)]
pub(super) fn test_directory(dir: &File, flag: &str) -> Option<File> {
    test_path_fd(dir, ".", flag)
}

#[cfg(test)]
fn test_path_fd(dir: &File, name: &str, flag: &str) -> Option<File> {
    std::env::var_os(flag)?;
    // Linux permits relative namespace operations on O_PATH but rejects
    // fsync on the same descriptor with EBADF.
    Some(File::from(
        openat(
            dir,
            name,
            OFlags::PATH | OFlags::CLOEXEC | OFlags::NOFOLLOW,
            Mode::empty(),
        )
        .expect("open path descriptor for the sync fault"),
    ))
}

pub(super) fn parse_record(bytes: &[u8]) -> Record {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Record::Unreadable;
    };
    let (open, rest) = if let Some(rest) = text.strip_prefix("open ") {
        (true, rest)
    } else if let Some(rest) = text.strip_prefix("done ") {
        (false, rest)
    } else {
        return Record::Unreadable;
    };
    let Some(rest) = rest.strip_suffix('\n') else {
        return Record::Unreadable;
    };
    let Ok(id) = rest.parse::<u64>() else {
        return Record::Unreadable;
    };
    if id < 1 || rest != id.to_string() {
        return Record::Unreadable;
    }
    if open {
        Record::Open(id)
    } else {
        Record::Done(id)
    }
}
