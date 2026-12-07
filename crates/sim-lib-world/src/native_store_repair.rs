// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One durable commit for one repair of an already published law.
//!
//! The law journal keeps the original operation. A later repair writes
//! `repair-<kind>-<case>` before it changes receipts. Fresh zero work
//! accepts the original receipts only while that file is absent. It
//! accepts a repair only after `done <id>` is positively committed.
//! A hold of that attempt keeps a visible `done` from counting.
//! `open <id>` is not zero work, even when the earlier bytes remain.
//! A failed attempt leaves the open record and the earlier law.

use std::cell::Cell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, fstat, openat, renameat_with, statat};

#[path = "native_store_repair_hold.rs"]
mod hold;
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

enum Ready {
    Intact,
    Repair,
    Unreadable,
}

#[derive(Clone, Copy)]
enum Prepared {
    Idle,
    Ready,
    Open(u64),
}

thread_local! {
    static PREPARED: Cell<Prepared> = const { Cell::new(Prepared::Idle) };
}

fn set_prepared(value: Prepared) {
    PREPARED.with(|cell| cell.set(value));
}

fn take_prepared() -> Prepared {
    PREPARED.with(|cell| cell.replace(Prepared::Idle))
}

pub(super) fn retain_closing(root: &std::path::Path, kind: &str, case: &str, close: bool) -> bool {
    set_prepared(Prepared::Idle);
    let Some(dir) = super::open_state(root, true) else {
        return false;
    };
    let Some(lock) = super::lock_file(&dir, true) else {
        return false;
    };
    if !super::sync_file(&dir) {
        return false;
    }
    let prior_open = matches!(read_record(&dir, kind, case), Record::Open(_));
    let repair = match begin(&dir, &lock, kind, case) {
        Begin::Ready => None,
        Begin::Refuse => return false,
        Begin::Open(id) => Some(id),
    };
    let name = format!("{kind}-{case}");
    let seen = super::classify(&dir, &name);
    // An open attempt can leave its own marker empty. Only that
    // private file is removed. Any other body stays where it is.
    let seen = if prior_open
        && matches!(seen, super::MarkerKind::Foreign)
        && own_spoiled_marker(&dir, &name)
    {
        if !retire_own_marker(&dir, &name) {
            return false;
        }
        super::MarkerKind::Absent
    } else {
        seen
    };
    let committed = match seen {
        super::MarkerKind::Foreign | super::MarkerKind::Unreadable => false,
        seen => super::commit::commit_case(&dir, &lock, kind, case, seen),
    };
    if !committed {
        return false;
    }
    let closed = match (repair, close) {
        (Some(id), true) => close_repair(&dir, kind, case, id),
        _ => true,
    };
    if closed && !close {
        set_prepared(match repair {
            Some(id) => Prepared::Open(id),
            None => Prepared::Ready,
        });
    }
    closed
}

pub(super) fn finish_open(root: &std::path::Path, kind: &str, case: &str) -> bool {
    let Some(dir) = super::open_state(root, false) else {
        return false;
    };
    let Some(lock) = super::lock_file(&dir, true) else {
        return false;
    };
    if !super::sync_file(&dir) {
        return false;
    }
    #[cfg(test)]
    if finish_sync_blocked() {
        return false;
    }
    let prepared = take_prepared();
    #[cfg(test)]
    rival_repair(&dir, kind, case);
    #[cfg(test)]
    drop_primary(&dir);
    match (prepared, read_record(&dir, kind, case)) {
        (Prepared::Open(id), Record::Open(found)) if id == found => {
            if !matches!(
                super::stage::primary_observed(&dir, &lock),
                super::stage::Observed::Sealed(_, _)
            ) {
                return false;
            }
            close_repair(&dir, kind, case, id)
        }
        (Prepared::Ready, Record::Absent) => true,
        (Prepared::Ready, Record::Done(_)) => hold::finish_done(&dir, kind, case),
        _ => false,
    }
}

pub(super) fn settled(dir: &File, kind: &str, case: &str) -> bool {
    match read_record(dir, kind, case) {
        Record::Absent => true,
        Record::Done(_) => !hold::pending(dir, kind, case),
        Record::Open(_) | Record::Unreadable => false,
    }
}

fn begin(dir: &File, lock: &File, kind: &str, case: &str) -> Begin {
    use crate::converge::caller_journal::{JournalState, journal_state};
    let record = read_record(dir, kind, case);
    match journal_state(kind, case) {
        JournalState::Unreadable => Begin::Refuse,
        JournalState::Absent => match record {
            Record::Open(id) => Begin::Open(id),
            Record::Done(id) => match open_next(dir, lock, kind, case, id) {
                Begin::Ready => {
                    if hold::pin_same(dir, kind, case) {
                        Begin::Ready
                    } else {
                        Begin::Refuse
                    }
                }
                other => other,
            },
            Record::Absent => Begin::Ready,
            Record::Unreadable => Begin::Refuse,
        },
        JournalState::Owned => match record {
            Record::Unreadable => Begin::Refuse,
            Record::Open(id) => Begin::Open(id),
            Record::Absent => admit(dir, lock, kind, case, 0),
            Record::Done(id) => admit(dir, lock, kind, case, id),
        },
    }
}

fn admit(dir: &File, lock: &File, kind: &str, case: &str, previous: u64) -> Begin {
    match probe_marker(dir, &format!("{kind}-{case}")) {
        Probe::Spoiled | Probe::Unreadable => Begin::Refuse,
        Probe::Other => open_next(dir, lock, kind, case, previous),
    }
}

enum Probe {
    Spoiled,
    Other,
    Unreadable,
}

fn probe_marker(dir: &File, name: &str) -> Probe {
    #[cfg(test)]
    if probe_blocked() {
        return Probe::Unreadable;
    }
    let named = match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => stat,
        Err(Errno::NOENT) => return Probe::Other,
        Err(_) => return Probe::Unreadable,
    };
    if !super::private_file(&named) || named.st_size != 0 {
        return Probe::Other;
    }
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return Probe::Unreadable;
    };
    let Ok(opened) = fstat(File::from(fd)) else {
        return Probe::Unreadable;
    };
    if opened.st_dev == named.st_dev
        && opened.st_ino == named.st_ino
        && super::private_file(&opened)
        && opened.st_size == 0
    {
        Probe::Spoiled
    } else {
        Probe::Other
    }
}

#[cfg(test)]
fn probe_blocked() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_EMPTY_PROBE").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

#[cfg(test)]
fn same_stat_blocked() -> bool {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEEN: AtomicUsize = AtomicUsize::new(0);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_SAME_STAT").is_some()
        && SEEN.fetch_add(1, Ordering::Relaxed) == 1
}

#[cfg(test)]
fn rival_repair(dir: &File, kind: &str, case: &str) {
    if std::env::var_os("SIM_WORLD_NATIVE_RIVAL_REPAIR").is_none() {
        return;
    }
    let _ = store(dir, &record_name(kind, case), "open 9\n");
}

#[cfg(test)]
fn drop_primary(dir: &File) {
    use rustix::fs::unlinkat;
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_PRIMARY").is_none() {
        return;
    }
    let _ = unlinkat(dir, "head", AtFlags::empty());
    let _ = unlinkat(dir, "seal", AtFlags::empty());
}

#[cfg(test)]
fn finish_sync_blocked() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC").is_some()
}

fn own_spoiled_marker(dir: &File, name: &str) -> bool {
    let Ok(named) = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    if !super::private_file(&named) || named.st_size != 0 {
        return false;
    }
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let Ok(opened) = fstat(File::from(fd)) else {
        return false;
    };
    opened.st_dev == named.st_dev
        && opened.st_ino == named.st_ino
        && super::private_file(&opened)
        && opened.st_size == 0
}

fn retire_own_marker(dir: &File, name: &str) -> bool {
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let file = File::from(fd);
    let Ok(opened) = fstat(&file) else {
        return false;
    };
    if !super::private_file(&opened) || opened.st_size != 0 {
        return false;
    }
    super::unlink_if_same(dir, name, &file)
        && super::name_absent(dir, name)
        && super::sync_directory(dir)
}

fn open_next(dir: &File, lock: &File, kind: &str, case: &str, previous: u64) -> Begin {
    match ready(dir, lock, kind, case) {
        Ready::Intact => return Begin::Ready,
        Ready::Unreadable => return Begin::Refuse,
        Ready::Repair => {}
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
    let open = format!("open {id}\n");
    if store(dir, &name, &format!("done {id}\n")) {
        return true;
    }
    if hold::pending(dir, kind, case) && matches!(read_record(dir, kind, case), Record::Done(_)) {
        return false;
    }
    if !store(dir, &name, &open) {
        let _ = rewrite_existing(dir, &name, &open);
    }
    false
}

fn ready(dir: &File, lock: &File, kind: &str, case: &str) -> Ready {
    let name = format!("{kind}-{case}");
    match super::classify(dir, &name) {
        super::MarkerKind::Committed => {}
        super::MarkerKind::Unreadable => return Ready::Unreadable,
        super::MarkerKind::Absent | super::MarkerKind::Pending | super::MarkerKind::Foreign => {
            return Ready::Repair;
        }
    }
    let head = match named(dir, "head") {
        Named::Bytes(bytes) => bytes,
        Named::Absent | Named::Foreign => return Ready::Repair,
        Named::Unreadable => return Ready::Unreadable,
    };
    let seal = match named(dir, "seal") {
        Named::Bytes(bytes) => bytes,
        Named::Absent | Named::Foreign => return Ready::Repair,
        Named::Unreadable => return Ready::Unreadable,
    };
    if head != seal || !receipt(&head) {
        return Ready::Repair;
    }
    let ledger = match super::read_ledger(dir) {
        None => return Ready::Unreadable,
        Some(super::LedgerRead::Absent) => return Ready::Repair,
        Some(super::LedgerRead::Present(bytes)) => bytes,
    };
    let Some(id) = seal_id(&seal) else {
        return Ready::Repair;
    };
    if super::head::digest_of(&ledger) != id {
        return Ready::Repair;
    }
    match super::head::parse(&ledger) {
        Some(parsed) if parsed.laws.iter().any(|law| law == &name) => {
            match super::head::match_lock(lock, parsed.dev, parsed.ino, &parsed.generation) {
                super::head::LockMatch::Yes => Ready::Intact,
                super::head::LockMatch::Unreadable => Ready::Unreadable,
                super::head::LockMatch::No | super::head::LockMatch::Different => Ready::Repair,
            }
        }
        _ => Ready::Repair,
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

enum Named {
    Bytes(Vec<u8>),
    Absent,
    Foreign,
    Unreadable,
}

fn named(dir: &File, name: &str) -> Named {
    #[cfg(test)]
    if name == "head" && std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_HEAD").is_some() {
        return Named::Unreadable;
    }
    let fd = match openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Named::Absent,
        Err(_) => return Named::Unreadable,
    };
    let file = File::from(fd);
    let Ok(stat) = fstat(&file) else {
        return Named::Unreadable;
    };
    if !super::private_file(&stat) {
        return Named::Foreign;
    }
    match read_limited(&file, 128) {
        Some(bytes) => Named::Bytes(bytes),
        None => Named::Unreadable,
    }
}

fn seal_id(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let id = text
        .strip_prefix("sha256 ")
        .and_then(|rest| rest.strip_suffix('\n'))?;
    (id.len() == 64
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
    .then(|| id.to_owned())
}

fn rewrite_existing(dir: &File, name: &str, bytes: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_REOPEN").is_some() {
        return false;
    }
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let mut file = File::from(fd);
    file.seek(SeekFrom::Start(0)).is_ok()
        && file.write_all(bytes.as_bytes()).is_ok()
        && file.set_len(bytes.len() as u64).is_ok()
        && super::sync_file(&file)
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
    let Some(mut file) = create_temp(dir, &temp, bytes) else {
        return false;
    };
    let wrote = file.write_all(bytes.as_bytes()).is_ok() && super::sync_file(&file);
    if !wrote {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if bytes.starts_with("done ") && !hold::pin_before_done(dir, name) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if renameat_with(dir, temp.as_str(), dir, name, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if !same_name(dir, name, &file) {
        if bytes.starts_with("done ") {
            let _ = hold::after_done(dir, name, false);
        } else {
            let _ = put_open(&mut file, bytes);
        }
        return false;
    }
    let published = !done_sync_blocked(bytes) && super::sync_directory(dir);
    if bytes.starts_with("done ") {
        return hold::after_done(dir, name, published);
    }
    if !published && !put_open(&mut file, bytes) {
        let _ = super::unlink_if_same(dir, name, &file);
    }
    published
}

fn put_open(file: &mut File, bytes: &str) -> bool {
    let Some(rest) = bytes.strip_prefix("done ") else {
        return false;
    };
    rewrite_fd(file, &format!("open {rest}"))
}

fn rewrite_fd(file: &mut File, bytes: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_REWRITE").is_some() {
        return false;
    }
    file.seek(SeekFrom::Start(0)).is_ok()
        && file.write_all(bytes.as_bytes()).is_ok()
        && file.set_len(bytes.len() as u64).is_ok()
        && super::sync_file(file)
}

pub(super) fn parent_sync_blocked(path: &std::path::Path) -> bool {
    #[cfg(test)]
    {
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_PARENT_SYNC").is_some()
            && std::fs::read(path.join("repair-deliver-native"))
                .is_ok_and(|bytes| bytes.starts_with(b"open "))
    }
    #[cfg(not(test))]
    {
        let _ = path;
        false
    }
}

fn create_temp(dir: &File, temp: &str, bytes: &str) -> Option<File> {
    if revert_create_blocked(bytes) {
        None
    } else {
        super::exclusive_create(dir, temp)
    }
}

fn revert_create_blocked(bytes: &str) -> bool {
    #[cfg(test)]
    {
        bytes.starts_with("open ")
            && REVERT_BLOCKED.load(std::sync::atomic::Ordering::Relaxed)
            && std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE").is_some()
    }
    #[cfg(not(test))]
    {
        let _ = bytes;
        false
    }
}

fn done_sync_blocked(bytes: &str) -> bool {
    #[cfg(test)]
    {
        if bytes.starts_with("done ")
            && std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC").is_some()
        {
            REVERT_BLOCKED.store(true, std::sync::atomic::Ordering::Relaxed);
            true
        } else {
            false
        }
    }
    #[cfg(not(test))]
    {
        let _ = bytes;
        false
    }
}

#[cfg(test)]
static REVERT_BLOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn same_name(dir: &File, name: &str, file: &File) -> bool {
    #[cfg(test)]
    if same_stat_blocked() {
        return false;
    }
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
