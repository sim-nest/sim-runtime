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

use crate::converge::caller_journal::{Observation, Operation, PreparedWrite};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, fstat, openat, renameat_with, statat};

#[path = "native_store_repair_receipt.rs"]
mod receipt;
use receipt::parse_record;

#[path = "native_store_repair_decision.rs"]
mod decision;
#[path = "native_store_repair_stage.rs"]
mod staged;
pub(crate) use staged::{GenerationCheck, named_delivery, settled_delivery, staged_bound};
pub(super) use staged::{staged_held, store_matches};

#[path = "native_store_repair_hold.rs"]
mod hold;
#[path = "native_store_repair_law.rs"]
mod law;
pub(super) use law::absent_seal_keeps_staged;
#[cfg(test)]
pub(crate) use law::verified_generation;
pub(crate) use law::{PublicationRecord, pin_done, publication_record};
use rustix::io::Errno;

pub(super) enum Record {
    Absent,
    Open(u64),
    Done(u64),
    Unreadable,
}

enum StoreOutcome {
    Settled,
    Unsettled,
    Failed,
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

enum Prepared {
    Ready,
    First(u64),
    Open(u64),
}

/// The receipt handles and repair transition owned by one law-only writer.
pub(crate) struct Settlement {
    note: decision::Note,
    repair: Prepared,
}

impl Settlement {
    pub(crate) fn open_id(&self) -> Option<u64> {
        match self.repair {
            Prepared::Ready => None,
            Prepared::Open(id) | Prepared::First(id) => Some(id),
        }
    }
}

#[cfg(test)]
pub(super) fn cleanup_ledger_miss() -> bool {
    decision::cleanup_ledger_miss()
}

pub(super) fn retain_closing(
    call: &Operation<'_>,
    kind: &str,
    case: &str,
    close: bool,
) -> Option<PreparedWrite> {
    crate::converge::caller_journal::clear_staged();
    let dir = call.open_root()?;
    let lock = super::lock_file(&dir, true)?;
    #[cfg(test)]
    law::mark_order();
    law::flock_directory(&dir)?;
    if !super::sync_file(&dir) {
        return None;
    }
    let parent = call.observe();
    if law::generation_unreadable(&dir, &parent) {
        return None;
    }
    let first = read_record(&dir, kind, case);
    #[cfg(test)]
    law::mark_order_observed(&first);
    if matches!(first, Record::Unreadable) {
        return None;
    }
    let prior_open = matches!(first, Record::Open(_));
    let repair = match begin(&dir, &lock, kind, case, &parent) {
        Begin::Ready => None,
        Begin::Refuse => return None,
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
            return None;
        }
        super::MarkerKind::Absent
    } else {
        seen
    };
    let before = decision::snap(&dir, &name);
    let committed = match seen {
        super::MarkerKind::Foreign | super::MarkerKind::Unreadable => false,
        seen => super::commit::commit_case(&dir, &lock, kind, case, seen, &parent),
    };
    if !committed {
        if let Some((id, true)) = repair
            && let Some(before) = before.as_ref()
        {
            decision::undo_open(&dir, &lock, kind, case, id, before);
        }
        return None;
    }
    if close {
        if let Some((id, _)) = repair
            && !close_repair(&dir, kind, case, id, &|| true)
        {
            return None;
        }
        // The convergence/recovery caller consumes its own staged bytes at publication.
        return Some(PreparedWrite::new(parent, None));
    }
    let settlement = Settlement {
        note: decision::remember(&dir, &lock)?,
        repair: repair.map_or(Prepared::Ready, |(id, _)| Prepared::Open(id)),
    };
    let mut write = PreparedWrite::new(
        parent,
        crate::converge::caller_journal::take_stage(kind, case),
    );
    write.settlement = Some(settlement);
    Some(write)
}

pub(crate) fn finish_open(
    call: &Operation<'_>,
    publication: &Observation,
    settlement: Settlement,
) -> bool {
    let (kind, case) = ("deliver", "native");
    let Some(dir) = call.open_root() else {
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
    #[cfg(test)]
    law::rival_repair(&dir, kind, case);
    #[cfg(test)]
    law::drop_primary(&dir);
    if !call.still_selects(publication) {
        return false;
    }
    #[cfg(test)]
    decision::hold_finish();
    if !settlement
        .note
        .qualifies(&dir, &lock, kind, case, publication)
    {
        return false;
    }
    let selected = || call.still_selects(publication);
    match (settlement.repair, read_record(&dir, kind, case)) {
        (Prepared::First(id), Record::Open(found)) if id == found => {
            receipt::finish_first(&dir, kind, case, id, call, publication)
        }
        (Prepared::Open(id), Record::Open(found)) if id == found => {
            close_repair(&dir, kind, case, id, &selected)
        }
        (Prepared::Ready, Record::Done(_)) => hold::finish_done(&dir, kind, case, &selected),
        _ => false,
    }
}

pub(super) fn settled(dir: &File, kind: &str, case: &str) -> bool {
    receipt::settled(dir, kind, case)
}

fn begin(dir: &File, lock: &File, kind: &str, case: &str, parent: &Observation) -> Begin {
    let record = read_record(dir, kind, case);
    match parent {
        Observation::Unreadable | Observation::Mismatch => Begin::Refuse,
        Observation::Empty => open_empty(dir, lock, kind, case, record),
        Observation::Absent => match record {
            Record::Open(id) => Begin::Open { id, created: false },
            Record::Done(id) => match probe_marker(dir, &format!("{kind}-{case}")) {
                Probe::Spoiled | Probe::Unreadable => Begin::Refuse,
                Probe::Other => match open_next(dir, lock, kind, case, id, parent) {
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
                Ready::Repair | Ready::Generation => open_record(dir, lock, kind, case, 0),
                Ready::Intact => match probe_marker(dir, &format!("{kind}-{case}")) {
                    Probe::Spoiled | Probe::Unreadable => Begin::Refuse,
                    Probe::Other => open_record(dir, lock, kind, case, 0),
                },
            },
            Record::Unreadable => Begin::Refuse,
        },
        Observation::Owned(..) => match record {
            Record::Unreadable => Begin::Refuse,
            Record::Open(id) => Begin::Open { id, created: false },
            Record::Absent => admit(dir, lock, kind, case, 0, parent),
            Record::Done(id) => admit(dir, lock, kind, case, id, parent),
        },
    }
}

fn open_empty(dir: &File, lock: &File, kind: &str, case: &str, record: Record) -> Begin {
    match record {
        Record::Unreadable => Begin::Refuse,
        Record::Open(id) => Begin::Open { id, created: false },
        Record::Absent => open_after_probe(dir, lock, kind, case, 0),
        Record::Done(id) => open_after_probe(dir, lock, kind, case, id),
    }
}

fn open_after_probe(dir: &File, lock: &File, kind: &str, case: &str, previous: u64) -> Begin {
    match probe_marker(dir, &format!("{kind}-{case}")) {
        Probe::Spoiled | Probe::Unreadable => Begin::Refuse,
        Probe::Other => open_record(dir, lock, kind, case, previous),
    }
}

fn admit(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    previous: u64,
    parent: &Observation,
) -> Begin {
    match probe_marker(dir, &format!("{kind}-{case}")) {
        Probe::Spoiled | Probe::Unreadable => Begin::Refuse,
        Probe::Other => open_next(dir, lock, kind, case, previous, parent),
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

fn open_next(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    previous: u64,
    parent: &Observation,
) -> Begin {
    match law::ready(dir, lock, kind, case, parent) {
        Ready::Intact if kind != "deliver" || previous != 0 => return Begin::Ready,
        Ready::Unreadable => return Begin::Refuse,
        Ready::Intact | Ready::Repair | Ready::Generation => {}
    }
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_EXIT_BEFORE_OPEN").is_some() {
        std::process::exit(91);
    }
    open_record(dir, lock, kind, case, previous)
}

fn open_record(dir: &File, lock: &File, kind: &str, case: &str, previous: u64) -> Begin {
    let Some(id) = hold::next_id(dir, kind, case, previous) else {
        return Begin::Refuse;
    };
    let before = decision::snap(dir, &format!("{kind}-{case}"));
    if store(dir, &record_name(kind, case), &format!("open {id}\n")) {
        return Begin::Open { id, created: true };
    }
    if let Some(before) = before.as_ref() {
        decision::drop_unsynced_open(dir, lock, kind, case, id, before);
    }
    Begin::Refuse
}

fn close_repair(dir: &File, kind: &str, case: &str, id: u64, selected: &dyn Fn() -> bool) -> bool {
    if hold::split_open(dir, kind, case) {
        return receipt::collapse_split_open(dir, kind, case, id, selected);
    }
    let name = record_name(kind, case);
    let open = format!("open {id}\n");
    match store_checked(dir, &name, &format!("done {id}\n"), selected) {
        StoreOutcome::Settled => return true,
        StoreOutcome::Unsettled => return false,
        StoreOutcome::Failed => {}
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
    let file = match open_record_file(dir, &record_name(kind, case)) {
        Ok(file) => file,
        Err(Errno::NOENT) => return Record::Absent,
        Err(_) => return Record::Unreadable,
    };
    read_limited(&file, 32).map_or(Record::Unreadable, |bytes| parse_record(&bytes))
}

fn open_record_file(dir: &File, name: &str) -> Result<File, Errno> {
    #[cfg(test)]
    if repair_read_missed() {
        return Err(Errno::IO);
    }
    hold::open_named(dir, name).map(File::from)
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
    matches!(
        store_checked(dir, name, bytes, &|| true),
        StoreOutcome::Settled
    )
}

fn store_checked(dir: &File, name: &str, bytes: &str, selected: &dyn Fn() -> bool) -> StoreOutcome {
    let temp = super::temp_name();
    let Some(mut file) = create_temp(dir, &temp, bytes) else {
        return StoreOutcome::Failed;
    };
    let wrote = file.write_all(bytes.as_bytes()).is_ok() && super::sync_file(&file);
    if !wrote {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return StoreOutcome::Failed;
    }
    if bytes.starts_with("done ") && !hold::pin_before_done(dir, name) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return StoreOutcome::Failed;
    }
    #[cfg(test)]
    if bytes.starts_with("done ") {
        crate::converge::caller_journal::pause_publication(
            "SIM_WORLD_NATIVE_PAUSE_PINNED_OPEN",
            "pinned-open",
        );
    }
    if renameat_with(dir, temp.as_str(), dir, name, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return StoreOutcome::Failed;
    }
    if !same_name(dir, name, &file) {
        if bytes.starts_with("done ") {
            let _ = hold::after_done(dir, name, false, selected);
            let _ = put_open(&mut file, bytes);
        } else {
            let _ = put_open(&mut file, bytes);
        }
        return StoreOutcome::Failed;
    }
    let published =
        !done_sync_blocked(bytes) && !open_sync_blocked(bytes) && super::sync_directory(dir);
    if bytes.starts_with("done ") {
        let released = hold::after_done(dir, name, published, selected);
        if !published {
            let _ = put_open(&mut file, bytes);
        }
        return released;
    }
    // A visible open record is not fresh zero work. Removing the name
    // would make this failed publication look finished.
    if published {
        StoreOutcome::Settled
    } else {
        StoreOutcome::Failed
    }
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
