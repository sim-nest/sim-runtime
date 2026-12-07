// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One durable commit for one repair of an already published law.
//!
//! The law journal keeps the original operation. A later repair writes
//! `repair-<kind>-<case>` before it changes receipts. Fresh zero work
//! accepts the original receipts only while that file is absent. It
//! accepts a repair only after the same attempt writes `done <id>`.
//! `open <id>` is not zero work, even when the earlier bytes remain.
//! A failed attempt leaves the open record and the earlier law.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, fstat, openat, renameat_with, statat};
use rustix::io::Errno;

enum Record {
    Absent,
    Open(u64),
    Done(u64),
    Unreadable,
}

enum Begin {
    Ready,
    Open(u64),
    Refuse,
}

pub(super) fn retain(root: &std::path::Path, kind: &str, case: &str) -> bool {
    let Some(dir) = super::open_state(root, true) else {
        return false;
    };
    let Some(lock) = super::lock_file(&dir, true) else {
        return false;
    };
    if !super::sync_file(&dir) {
        return false;
    }
    let repair = match begin(&dir, kind, case) {
        Begin::Ready => None,
        Begin::Refuse => return false,
        Begin::Open(id) => Some(id),
    };
    let name = format!("{kind}-{case}");
    let committed = match super::classify(&dir, &name) {
        super::MarkerKind::Foreign => false,
        seen => super::commit::commit_case(&dir, &lock, kind, case, seen),
    };
    if !committed {
        return false;
    }
    match repair {
        None => true,
        Some(id) => close_repair(&dir, kind, case, id),
    }
}

pub(super) fn settled(dir: &File, kind: &str, case: &str) -> bool {
    matches!(
        read_record(dir, kind, case),
        Record::Absent | Record::Done(_)
    )
}

fn begin(dir: &File, kind: &str, case: &str) -> Begin {
    if !crate::converge::caller_journal::owns(kind, case, None) {
        return Begin::Ready;
    }
    match read_record(dir, kind, case) {
        Record::Unreadable => Begin::Refuse,
        Record::Open(id) => Begin::Open(id),
        Record::Absent => open_next(dir, kind, case, 0),
        Record::Done(id) => open_next(dir, kind, case, id),
    }
}

fn open_next(dir: &File, kind: &str, case: &str, previous: u64) -> Begin {
    if receipts_ready(dir, kind, case) {
        return Begin::Ready;
    }
    let Some(id) = previous.checked_add(1) else {
        return Begin::Refuse;
    };
    if store(dir, &record_name(kind, case), &format!("open {id}\n")) {
        Begin::Open(id)
    } else {
        Begin::Refuse
    }
}

fn close_repair(dir: &File, kind: &str, case: &str, id: u64) -> bool {
    let name = record_name(kind, case);
    if store(dir, &name, &format!("done {id}\n")) {
        return true;
    }
    let _ = store(dir, &name, &format!("open {id}\n"));
    false
}

fn receipts_ready(dir: &File, kind: &str, case: &str) -> bool {
    let name = format!("{kind}-{case}");
    if !matches!(super::classify(dir, &name), super::MarkerKind::Committed) {
        return false;
    }
    match (body(dir, "head"), body(dir, "seal")) {
        (Some(head), Some(seal)) => head == seal && receipt(&head),
        _ => false,
    }
}

fn receipt(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let Some(id) = text
        .strip_prefix("sha256 ")
        .and_then(|rest| rest.strip_suffix('\n'))
    else {
        return false;
    };
    id.len() == 64
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn read_record(dir: &File, kind: &str, case: &str) -> Record {
    let name = record_name(kind, case);
    let fd = match openat(
        dir,
        name.as_str(),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Record::Absent,
        Err(_) => return Record::Unreadable,
    };
    let Some(bytes) = read_limited(&File::from(fd), 32) else {
        return Record::Unreadable;
    };
    parse_record(&bytes)
}

fn parse_record(bytes: &[u8]) -> Record {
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
    if rest.is_empty() || rest.len() > 1 && rest.starts_with('0') {
        return Record::Unreadable;
    }
    let Ok(id) = rest.parse::<u64>() else {
        return Record::Unreadable;
    };
    if open {
        Record::Open(id)
    } else {
        Record::Done(id)
    }
}

fn body(dir: &File, name: &str) -> Option<Vec<u8>> {
    let fd = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    read_limited(&File::from(fd), 128)
}

fn read_limited(file: &File, limit: u64) -> Option<Vec<u8>> {
    let stat = fstat(file).ok()?;
    if stat.st_size < 0 || stat.st_size as u64 > limit {
        return None;
    }
    let mut owned = file.try_clone().ok()?;
    owned.seek(SeekFrom::Start(0)).ok()?;
    let mut bytes = vec![0_u8; stat.st_size as usize];
    if owned.read(&mut bytes).ok()? != bytes.len() {
        return None;
    }
    Some(bytes)
}

fn store(dir: &File, name: &str, bytes: &str) -> bool {
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return false;
    };
    let wrote = file.write_all(bytes.as_bytes()).is_ok() && super::sync_file(&file);
    if !wrote {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if renameat_with(dir, temp.as_str(), dir, name, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if !same_name(dir, name, &file) {
        return false;
    }
    super::sync_directory(dir)
}

fn same_name(dir: &File, name: &str, file: &File) -> bool {
    let Ok(opened) = fstat(file) else {
        return false;
    };
    let Ok(named) = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    opened.st_dev == named.st_dev && opened.st_ino == named.st_ino
}

fn record_name(kind: &str, case: &str) -> String {
    format!("repair-{kind}-{case}")
}
