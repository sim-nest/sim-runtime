// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One durable commit for one repair of an already published law.
//!
//! Zero work is the synced head that matches the synced ledger and the
//! current lock. A missing repair file is not that decision. A later
//! repair writes `repair-<kind>-<case>` before it changes receipts.
//! `done <id>` counts only while its hold is absent. An absent repair
//! file counts only when that hold name is absent too. `open <id>` is
//! not zero work. A missed first read does not commit or finish. A
//! failed attempt that changed receipts keeps its open record. A failed
//! attempt removes only the open record it just wrote, and only when one
//! look shows the primary seal is absent and the law is in the backup.

use std::cell::Cell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, fstat, openat, renameat_with, statat};

#[path = "native_store_repair_decision.rs"]
mod decision;
#[path = "native_store_repair_stage.rs"]
mod staged;
pub(crate) use staged::{GenerationCheck, staged_bound};
pub(super) use staged::{staged_law, store_matches};

pub(super) fn staged_held(dir: &File, lock: &File, kind: &str, case: &str) -> bool {
    staged_law(dir, lock, kind, case)
        && matches!(
            super::stage::seal_of(dir, lock, super::stage::PRIMARY),
            super::stage::Seal::Match(_)
        )
}

#[path = "native_store_repair_hold.rs"]
mod hold;
#[path = "native_store_repair_law.rs"]
mod law;
pub(super) use law::absent_seal_keeps_staged;
#[cfg(test)]
pub(crate) use law::verified_generation;
pub(crate) use law::{pin_done, unlocked_blocks, verify_bound_generation};
use rustix::io::Errno;

pub(super) enum Record {
    Absent,
    Open(u64),
    Done(u64),
    Unreadable,
}

enum Begin {
    Ready,
    Open { id: u64, created: bool },
    Refuse,
}

enum Ready {
    Intact,
    Repair,
    Generation,
    Unreadable,
}

#[derive(Clone, Copy)]
enum Prepared {
    Idle,
    Ready,
    First(u64),
    Open(u64),
}

thread_local! {
    static PREPARED: Cell<Prepared> = const { Cell::new(Prepared::Idle) };
}

#[cfg(test)]
pub(super) fn cleanup_ledger_miss() -> bool {
    decision::cleanup_ledger_miss()
}

fn set_prepared(value: Prepared) {
    PREPARED.with(|cell| cell.set(value));
}

fn take_prepared() -> Prepared {
    PREPARED.with(|cell| cell.replace(Prepared::Idle))
}

pub(super) fn retain_closing(root: &std::path::Path, kind: &str, case: &str, close: bool) -> bool {
    crate::converge::caller_journal::clear_carried_owned();
    crate::converge::caller_journal::clear_staged();
    crate::converge::caller_journal::clear_published();
    crate::converge::caller_journal::note_open_repair(None);
    decision::clear();
    set_prepared(Prepared::Idle);
    if law::generation_unreadable(root, kind, case) {
        return false;
    }
    let Some(dir) = super::open_state(root, true) else {
        return false;
    };
    let Some(lock) = super::lock_file(&dir, true) else {
        return false;
    };
    #[cfg(test)]
    law::mark_order();
    if law::flock_directory(&dir).is_none() {
        return false;
    }
    if !super::sync_file(&dir) {
        return false;
    }
    let first = read_record(&dir, kind, case);
    #[cfg(test)]
    law::mark_order_observed(&first);
    if matches!(first, Record::Unreadable) {
        return false;
    }
    let prior_open = matches!(first, Record::Open(_));
    let repair = match begin(&dir, &lock, kind, case) {
        Begin::Ready => None,
        Begin::Refuse => return false,
        Begin::Open { id, created } => Some((id, created)),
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
    let before = decision::snap(&dir, &name);
    let committed = match seen {
        super::MarkerKind::Foreign | super::MarkerKind::Unreadable => false,
        seen => super::commit::commit_case(&dir, &lock, kind, case, seen),
    };
    if !committed {
        if let Some((id, true)) = repair
            && let Some(before) = before.as_ref()
        {
            decision::undo_open(&dir, &lock, kind, case, id, before);
        }
        return false;
    }
    let closed = match (repair, close) {
        (Some((id, _)), true) => close_repair(&dir, kind, case, id),
        _ => true,
    };
    if closed && !close && !decision::remember(&dir, &lock) {
        return false;
    }
    if closed && !close {
        set_prepared(match repair {
            Some((id, _)) => Prepared::Open(id),
            None => Prepared::Ready,
        });
        crate::converge::caller_journal::note_open_repair(repair.map(|(id, _)| id));
        crate::converge::caller_journal::note_owned_journal(repair.is_none(), kind, case);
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
    if law::flock_directory(&dir).is_none() || !super::sync_file(&dir) {
        return false;
    }
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_FINISH_SYNC").is_some() {
        return false;
    }
    let prepared = take_prepared();
    #[cfg(test)]
    law::rival_repair(&dir, kind, case);
    #[cfg(test)]
    drop_primary(&dir);
    if !crate::converge::caller_journal::published_is_current(root, kind, case) {
        return false;
    }
    #[cfg(test)]
    decision::hold_finish();
    match (prepared, read_record(&dir, kind, case)) {
        (Prepared::First(id), Record::Open(found)) if id == found => {
            primaries_sealed(&dir, &lock) && law::finish_first(&dir, kind, case)
        }
        (Prepared::Open(id), Record::Open(found)) if id == found => {
            primaries_sealed(&dir, &lock) && close_repair(&dir, kind, case, id)
        }
        (Prepared::Ready, Record::Absent) => {
            primaries_sealed(&dir, &lock) && hold::hold_absent(&dir, kind, case)
        }
        (Prepared::Ready, Record::Done(_)) => {
            decision::same(&dir, &lock)
                && (primaries_sealed(&dir, &lock)
                    || law::absent_seal_keeps_staged(&dir, &lock, kind, case))
                && hold::finish_done(&dir, kind, case)
        }
        _ => false,
    }
}

pub(super) fn settled(dir: &File, kind: &str, case: &str) -> bool {
    match read_record(dir, kind, case) {
        Record::Absent => hold::hold_absent(dir, kind, case),
        Record::Done(_) => !hold::pending(dir, kind, case),
        Record::Open(_) | Record::Unreadable => false,
    }
}

fn begin(dir: &File, lock: &File, kind: &str, case: &str) -> Begin {
    use crate::converge::caller_journal::{JournalState, journal_state};
    let record = read_record(dir, kind, case);
    match journal_state(kind, case) {
        JournalState::Unreadable => Begin::Refuse,
        JournalState::Empty => open_empty(dir, kind, case, record),
        JournalState::Absent => match record {
            Record::Open(id) => Begin::Open { id, created: false },
            Record::Done(id) => match probe_marker(dir, &format!("{kind}-{case}")) {
                Probe::Spoiled | Probe::Unreadable => Begin::Refuse,
                Probe::Other => match open_next(dir, lock, kind, case, id) {
                    Begin::Ready => {
                        if hold::pin_same(dir, kind, case) {
                            Begin::Ready
                        } else {
                            Begin::Refuse
                        }
                    }
                    other => other,
                },
            },
            Record::Absent => match law::sealed(dir, lock, kind, case) {
                Ready::Unreadable => Begin::Refuse,
                Ready::Repair if law::store_is_new(dir, kind, case) => Begin::Ready,
                Ready::Repair | Ready::Generation => open_record(dir, kind, case, 0),
                Ready::Intact => match probe_marker(dir, &format!("{kind}-{case}")) {
                    Probe::Spoiled | Probe::Unreadable => Begin::Refuse,
                    Probe::Other => open_record(dir, kind, case, 0),
                },
            },
            Record::Unreadable => Begin::Refuse,
        },
        JournalState::Owned => match record {
            Record::Unreadable => Begin::Refuse,
            Record::Open(id) => Begin::Open { id, created: false },
            Record::Absent => admit(dir, lock, kind, case, 0),
            Record::Done(id) => admit(dir, lock, kind, case, id),
        },
    }
}

fn open_empty(dir: &File, kind: &str, case: &str, record: Record) -> Begin {
    match record {
        Record::Unreadable => Begin::Refuse,
        Record::Open(id) => Begin::Open { id, created: false },
        Record::Absent => open_after_probe(dir, kind, case, 0),
        Record::Done(id) => open_after_probe(dir, kind, case, id),
    }
}

fn open_after_probe(dir: &File, kind: &str, case: &str, previous: u64) -> Begin {
    match probe_marker(dir, &format!("{kind}-{case}")) {
        Probe::Spoiled | Probe::Unreadable => Begin::Refuse,
        Probe::Other => open_record(dir, kind, case, previous),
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
fn repair_read_missed() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_READ").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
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
fn drop_primary(dir: &File) {
    use rustix::fs::unlinkat;
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_PRIMARY").is_none() {
        return;
    }
    let _ = unlinkat(dir, "head", AtFlags::empty());
    let _ = unlinkat(dir, "seal", AtFlags::empty());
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
    match law::ready(dir, lock, kind, case) {
        Ready::Intact => return Begin::Ready,
        Ready::Unreadable => return Begin::Refuse,
        Ready::Repair | Ready::Generation => {}
    }
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_EXIT_BEFORE_OPEN").is_some() {
        std::process::exit(91);
    }
    open_record(dir, kind, case, previous)
}

fn open_record(dir: &File, kind: &str, case: &str, previous: u64) -> Begin {
    let Some(id) = hold::next_id(dir, kind, case, previous) else {
        return Begin::Refuse;
    };
    let before = decision::snap(dir, &format!("{kind}-{case}"));
    if store(dir, &record_name(kind, case), &format!("open {id}\n")) {
        return Begin::Open { id, created: true };
    }
    if let Some(before) = before.as_ref() {
        decision::drop_unsynced_open(dir, kind, case, id, before);
    }
    Begin::Refuse
}

fn primaries_sealed(dir: &File, lock: &File) -> bool {
    decision::same(dir, lock)
}

fn close_repair(dir: &File, kind: &str, case: &str, id: u64) -> bool {
    let name = record_name(kind, case);
    let open = format!("open {id}\n");
    if store(dir, &name, &format!("done {id}\n")) {
        return true;
    }
    let seen = read_record(dir, kind, case);
    let absent = matches!(seen, Record::Absent);
    let pending = hold::pending(dir, kind, case);
    let is_open = matches!(seen, Record::Open(_));
    if (pending && !is_open && !absent) || (absent && hold::reserves(dir, kind, case, id)) {
        return false;
    }
    if !store(dir, &name, &open) {
        let _ = rewrite_existing(dir, &name, &open);
    }
    false
}

pub(super) fn read_record(dir: &File, kind: &str, case: &str) -> Record {
    #[cfg(test)]
    if repair_read_missed() {
        return Record::Unreadable;
    }
    let name = record_name(kind, case);
    let fd = match hold::open_named(dir, &name) {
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
            let _ = put_open(&mut file, bytes);
        } else {
            let _ = put_open(&mut file, bytes);
        }
        return false;
    }
    let published =
        !done_sync_blocked(bytes) && !open_sync_blocked(bytes) && super::sync_directory(dir);
    if bytes.starts_with("done ") {
        let released = hold::after_done(dir, name, published);
        if !published {
            let _ = put_open(&mut file, bytes);
        }
        return released;
    }
    // A visible open record is not fresh zero work. Removing the name
    // would make this failed publication look finished.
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

fn open_sync_blocked(bytes: &str) -> bool {
    #[cfg(test)]
    {
        if !bytes.starts_with("open ") {
            return false;
        }
        if std::env::var_os("SIM_WORLD_NATIVE_FAIL_OPEN_DIR_SYNC").is_some() {
            return true;
        }
        if std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_OPEN_SYNC").is_none() {
            return false;
        }
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        SEEN.fetch_add(1, Ordering::Relaxed) >= 1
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
