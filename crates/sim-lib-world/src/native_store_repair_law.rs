// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether a sealed law is already on disk.
//!
//! The marker is not the law. A later call may replace a missing marker
//! only after it has recorded an open repair. A first install has no
//! head, seal, ledger, marker, or backup, and that call may publish
//! directly. Any one of those witnesses is an existing delivery. Losing
//! one of them is an incomplete repair and records open before another
//! publication.

use crate::converge::caller_journal::Observation;
use std::fs::File;

use rustix::fs::{AtFlags, FlockOperation, Mode, OFlags, flock, fstat, openat, statat};
use rustix::io::Errno;

pub(super) fn ready(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    parent: &Observation,
) -> super::Ready {
    let name = format!("{kind}-{case}");
    match super::super::classify(dir, &name) {
        super::super::MarkerKind::Committed => {}
        super::super::MarkerKind::Unreadable => return super::Ready::Unreadable,
        super::super::MarkerKind::Absent
        | super::super::MarkerKind::Pending
        | super::super::MarkerKind::Foreign => return super::Ready::Repair,
    }
    if matches!(
        super::super::stage::seal_of(dir, lock, super::super::stage::PRIMARY),
        super::super::stage::Seal::Unreadable
    ) {
        return super::Ready::Unreadable;
    }
    if super::staged::staged_law(dir, lock, kind, case, parent) {
        return match super::super::stage::seal_of(dir, lock, super::super::stage::PRIMARY) {
            super::super::stage::Seal::Match(_) => super::Ready::Intact,
            super::super::stage::Seal::Unreadable => super::Ready::Unreadable,
            super::super::stage::Seal::Absent => staged_without_seal(dir, lock, &name),
        };
    }
    sealed_name(dir, lock, &name)
}

pub(super) fn sealed(dir: &File, lock: &File, kind: &str, case: &str) -> super::Ready {
    sealed_name(dir, lock, &format!("{kind}-{case}"))
}

pub(super) fn store_is_new(dir: &File, kind: &str, case: &str) -> bool {
    witness_absent(dir, "head")
        && witness_absent(dir, "seal")
        && witness_absent(dir, "ledger")
        && witness_absent(dir, &format!("{kind}-{case}"))
        && witness_absent(dir, "head.bak")
        && witness_absent(dir, "seal.bak")
        && witness_absent(dir, "ledger.bak")
}

fn witness_absent(dir: &File, name: &str) -> bool {
    matches!(
        statat(dir, name, AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    )
}

enum Backup {
    Keeps,
    Lost,
    Unreadable,
}

fn backup_witness(dir: &File, lock: &File, name: &str) -> Backup {
    let primary = match super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.1) {
        Ok(value) => value,
        Err(super::super::stage::Seal::Unreadable) => return Backup::Unreadable,
        Err(_) => return Backup::Lost,
    };
    let backup = match super::super::stage::receipt_hex(dir, super::super::stage::BAK.1) {
        Ok(value) => value,
        Err(super::super::stage::Seal::Unreadable) => return Backup::Unreadable,
        Err(_) => return Backup::Lost,
    };
    if primary != backup {
        if seal_receipt_unreadable(dir) {
            return Backup::Unreadable;
        }
        if !seals_match(dir, lock) {
            return Backup::Lost;
        }
    }
    match super::super::stage::seal_of(dir, lock, super::super::stage::BAK) {
        super::super::stage::Seal::Unreadable => Backup::Unreadable,
        super::super::stage::Seal::Absent => Backup::Lost,
        super::super::stage::Seal::Match(bytes) => {
            if super::super::head::parse(&bytes)
                .is_some_and(|parsed| parsed.laws.iter().any(|law| law == name))
            {
                Backup::Keeps
            } else {
                Backup::Lost
            }
        }
    }
}

fn sealed_name(dir: &File, lock: &File, name: &str) -> super::Ready {
    let head = match named(dir, "head") {
        Named::Bytes(bytes) => bytes,
        Named::Absent | Named::Foreign => return super::Ready::Repair,
        Named::Unreadable => return super::Ready::Unreadable,
    };
    let seal = match named(dir, "seal") {
        Named::Bytes(bytes) => bytes,
        Named::Absent => match backup_witness(dir, lock, name) {
            Backup::Keeps => return super::Ready::Intact,
            Backup::Unreadable => return super::Ready::Unreadable,
            Backup::Lost => return super::Ready::Repair,
        },
        Named::Foreign => return super::Ready::Repair,
        Named::Unreadable => return super::Ready::Unreadable,
    };
    if head != seal || !receipt(&head) {
        let witness = backup_witness(dir, lock, name);
        let heads_differ = match (
            super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.1),
            super::super::stage::receipt_hex(dir, super::super::stage::BAK.1),
        ) {
            (Ok(primary), Ok(backup)) => primary != backup,
            _ => false,
        };
        if heads_differ && seals_match(dir, lock) && matches!(witness, Backup::Keeps) {
            return super::Ready::Intact;
        }
        if matches!(witness, Backup::Unreadable) {
            return super::Ready::Unreadable;
        }
        return super::Ready::Repair;
    }
    let ledger = match super::super::read_ledger(dir) {
        None => return super::Ready::Unreadable,
        Some(super::super::LedgerRead::Absent) => return super::Ready::Repair,
        Some(super::super::LedgerRead::Present(bytes)) => bytes,
    };
    let Some(id) = seal_id(&seal) else {
        return super::Ready::Repair;
    };
    if super::super::head::digest_of(&ledger) != id {
        return super::Ready::Repair;
    }
    match super::super::head::parse(&ledger) {
        Some(parsed) if parsed.laws.iter().any(|law| law == name) => {
            match super::super::head::match_lock(lock, parsed.dev, parsed.ino, &parsed.generation) {
                super::super::head::LockMatch::Yes => super::Ready::Intact,
                super::super::head::LockMatch::Unreadable => super::Ready::Unreadable,
                super::super::head::LockMatch::No | super::super::head::LockMatch::Different => {
                    super::Ready::Generation
                }
            }
        }
        _ => super::Ready::Repair,
    }
}

/// The generation checked while the shared lock was held.
///
/// `Some(None)` is a plain head. `Some(Some(pair))` is that generation.
/// The lock ends when this returns, so a later head read is a different
/// generation. Callers record `pair` and do not read the head again.
#[cfg(test)]
pub(crate) fn verified_generation(
    root: &std::path::Path,
    kind: &str,
    case: &str,
) -> Option<Option<(String, String)>> {
    match crate::converge::caller_journal::bound_in(root, kind, case) {
        crate::converge::caller_journal::Bound::Plain => Some(None),
        crate::converge::caller_journal::Bound::Unreadable => None,
        crate::converge::caller_journal::Bound::Mismatch => None,
        crate::converge::caller_journal::Bound::Generation(name, digest) => matches!(
            verify_bound_generation(root, kind, case, &name, &digest),
            super::GenerationCheck::Current
        )
        .then_some(Some((name, digest))),
    }
}

#[cfg(test)]
fn verify_bound_generation(
    root: &std::path::Path,
    kind: &str,
    case: &str,
    name: &str,
    digest: &str,
) -> super::GenerationCheck {
    let Some(dir) = super::super::open_state(root, false) else {
        return super::GenerationCheck::Unverified;
    };
    let Some(lock) = super::super::lock_file(&dir, false) else {
        return super::GenerationCheck::Unverified;
    };
    super::staged::staged_bound(&dir, &lock, kind, case, name, digest)
}

pub(super) fn generation_unreadable(
    dir: &File,
    parent: &crate::converge::caller_journal::Observation,
) -> bool {
    use crate::converge::caller_journal::Observation;
    match parent {
        Observation::Owned(_, Some((name, _))) => super::staged::staged_unreadable(dir, name),
        Observation::Mismatch | Observation::Unreadable => true,
        Observation::Absent | Observation::Empty | Observation::Owned(_, None) => false,
    }
}

pub(in super::super) fn absent_seal_keeps_staged(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    parent: &Observation,
) -> bool {
    let name = format!("{kind}-{case}");
    if !super::staged::staged_law(dir, lock, kind, case, parent) {
        return false;
    }
    if !matches!(
        super::super::stage::seal_of(dir, lock, super::super::stage::PRIMARY),
        super::super::stage::Seal::Absent
    ) {
        return false;
    }
    if !matches!(staged_without_seal(dir, lock, &name), super::Ready::Intact) {
        return false;
    }
    let super::super::stage::Seal::Match(bytes) =
        super::super::stage::seal_of(dir, lock, super::super::stage::BAK)
    else {
        return false;
    };
    super::super::head::parse(&bytes).is_some()
}

fn staged_without_seal(dir: &File, lock: &File, name: &str) -> super::Ready {
    match (
        super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.1),
        super::super::stage::receipt_hex(dir, super::super::stage::BAK.1),
    ) {
        (Err(super::super::stage::Seal::Unreadable), _)
        | (_, Err(super::super::stage::Seal::Unreadable)) => super::Ready::Unreadable,
        (Err(super::super::stage::Seal::Absent), _) => super::Ready::Repair,
        (Ok(primary), Ok(backup)) if primary == backup => backup_seal(dir, lock),
        _ if seals_match(dir, lock) => super::Ready::Intact,
        _ => sealed_name(dir, lock, name),
    }
}

fn backup_seal(dir: &File, lock: &File) -> super::Ready {
    match super::super::stage::seal_of(dir, lock, super::super::stage::BAK) {
        super::super::stage::Seal::Match(_) => super::Ready::Intact,
        super::super::stage::Seal::Unreadable => super::Ready::Unreadable,
        super::super::stage::Seal::Absent => super::Ready::Repair,
    }
}

fn seal_receipt_unreadable(dir: &File) -> bool {
    matches!(
        super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.2),
        Err(super::super::stage::Seal::Unreadable)
    ) || matches!(
        super::super::stage::receipt_hex(dir, super::super::stage::BAK.2),
        Err(super::super::stage::Seal::Unreadable)
    )
}

fn seals_match(dir: &File, lock: &File) -> bool {
    if matches!(
        super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.2),
        Err(super::super::stage::Seal::Unreadable)
    ) {
        return false;
    }
    let (Ok(primary), Ok(backup)) = (
        super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.2),
        super::super::stage::receipt_hex(dir, super::super::stage::BAK.2),
    ) else {
        return false;
    };
    primary == backup
        && matches!(
            super::super::stage::seal_of(dir, lock, super::super::stage::BAK),
            super::super::stage::Seal::Match(_)
        )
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
    if !super::super::private_file(&stat) {
        return Named::Foreign;
    }
    match super::read_limited(&file, 128) {
        Some(bytes) => Named::Bytes(bytes),
        None => Named::Unreadable,
    }
}

pub(super) fn flock_directory(dir: &File) -> Option<()> {
    flock(dir, FlockOperation::LockExclusive).ok()
}

#[cfg(test)]
pub(super) fn mark_order() {
    if std::env::var_os("SIM_WORLD_NATIVE_MARK_ORDER").is_none() {
        return;
    }
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    let _ = std::fs::write(std::path::Path::new(&root).join("order-waiting"), b"1\n");
}

#[cfg(test)]
pub(super) fn mark_order_observed(record: &super::Record) {
    if std::env::var_os("SIM_WORLD_NATIVE_MARK_ORDER").is_none() {
        return;
    }
    let (Some(root), super::Record::Open(id)) = (std::env::var_os("SIM_WORLD_NATIVE_DIR"), record)
    else {
        return;
    };
    std::fs::write(
        std::path::Path::new(&root).join("order-observed"),
        format!("open {id}\n"),
    )
    .expect("record the rival's first read under the directory flock");
}

#[cfg(test)]
pub(super) fn rival_repair(dir: &File, kind: &str, case: &str) {
    if std::env::var_os("SIM_WORLD_NATIVE_RIVAL_REPAIR").is_some() {
        let _ = super::store(dir, &super::record_name(kind, case), "open 9\n");
    }
}

pub(crate) fn unlocked_blocks(
    dir: &File,
    kind: &str,
    case: &str,
    same_done: bool,
    prepared: bool,
) -> (bool, bool, Option<u64>) {
    // The triple is whether the append is blocked, whether the
    // admitted record is an existing done, and the open id when
    // that record is open. The caller uses this classification.
    // A later read is not a second chance. Unreadable refuses.
    let mut classified = None;
    // A repair this process prepared may reach the journal only when no
    // other hold still keeps a body. The same-inode done is not that
    // prepared open. Its named lock still publishes it so a lost
    // acknowledgement can rewrite that id.
    if prepared && !same_done && !super::hold::hold_absent(dir, kind, case) {
        let record = super::read_record(dir, kind, case);
        let recoverable =
            matches!(record, super::Record::Done(_)) && !super::hold::foreign_hold(dir, kind, case);
        if !recoverable {
            return (true, false, None);
        }
        classified = Some(record);
    }
    let record = classified.unwrap_or_else(|| super::read_record(dir, kind, case));
    let blocks = match &record {
        // A missing name is a first publication only when the hold is
        // missing too. A held done must not reach the journal.
        super::Record::Absent => !super::hold::hold_absent(dir, kind, case),
        // `same_done` keeps a same-inode acknowledgement blocked. A named
        // lock passes false so that done can still be published and a lost
        // confirmation can rewrite its own id to open.
        super::Record::Done(_) => {
            if same_done {
                super::hold::pending(dir, kind, case)
            } else {
                super::hold::foreign_hold(dir, kind, case)
            }
        }
        super::Record::Unreadable => true,
        _ if prepared && !same_done => false,
        _ => true,
    };
    let open_id = match &record {
        super::Record::Open(id) if !blocks => Some(*id),
        _ => None,
    };
    (
        blocks,
        !blocks && matches!(record, super::Record::Done(_)),
        open_id,
    )
}

#[cfg(test)]
pub(super) fn pause_done(visible: bool) {
    if !visible || std::env::var_os("SIM_WORLD_NATIVE_PAUSE_DONE").is_none() {
        return;
    }
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let _ = std::fs::write(root.join("done-visible"), b"1\n");
    let started = std::time::Instant::now();
    loop {
        if root.join("done-release").exists() {
            break;
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            panic!("done release timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

pub(crate) fn pin_done(
    dir: &File,
    kind: &str,
    case: &str,
    absent: bool,
    settlement: Option<&mut super::Settlement>,
    owned: bool,
) -> bool {
    if !absent {
        // The caller already classified this record as done under the
        // publication lock. There is no second read. A failed link
        // refuses the append, so a cold reader cannot treat that done
        // as zero work.
        return super::hold::pin_same(dir, kind, case);
    }
    let Some(settlement) = settlement else {
        return true;
    };
    // Both first publication and recovery remain open until finish.
    let Some(id) = super::hold::next_id(dir, kind, case, 0) else {
        return false;
    };
    let wrote = super::store(
        dir,
        &super::record_name(kind, case),
        &format!("open {id}\n"),
    );
    if !wrote {
        return false;
    }
    settlement.repair = if owned {
        super::Prepared::Open(id)
    } else {
        super::Prepared::First(id)
    };
    true
}

/// Keep the current open record reachable throughout hold removal. The
/// receipt switch retains both inodes until its actual outcome is resolved.
pub(super) fn finish_first(
    dir: &File,
    kind: &str,
    case: &str,
    id: u64,
    call: &crate::converge::caller_journal::Operation<'_>,
    publication: &Observation,
) -> bool {
    use rustix::fs::{RenameFlags, renameat_with};
    use std::io::Write;

    let name = super::record_name(kind, case);
    let Ok(fd) = super::hold::open_named(dir, &name) else {
        return false;
    };
    let open = File::from(fd);
    let pending = format!("open {id}\n");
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

    let temp = super::super::temp_name();
    let Some(mut done) = super::super::exclusive_create(dir, &temp) else {
        return false;
    };
    let body = format!("done {id}\n");
    if done.write_all(body.as_bytes()).is_err()
        || super::done_sync_blocked(&body)
        || !super::super::sync_file(&done)
    {
        let _ = super::super::unlink_if_same(dir, &temp, &done);
        return false;
    }

    #[cfg(test)]
    let switch_fd = test_directory(dir, "SIM_WORLD_NATIVE_FIRST_SWITCH_PATH_FD");
    #[cfg(test)]
    let switch_dir = switch_fd.as_ref().unwrap_or(dir);
    #[cfg(not(test))]
    let switch_dir = dir;
    let exchanged = renameat_with(
        switch_dir,
        temp.as_str(),
        switch_dir,
        name.as_str(),
        RenameFlags::EXCHANGE,
    );
    #[cfg(test)]
    let exchanged = if std::env::var_os("SIM_WORLD_NATIVE_LOSE_FIRST_EXCHANGE_ACK").is_some() {
        Err(Errno::IO)
    } else {
        exchanged
    };
    let durable = super::super::sync_directory(switch_dir);
    // Inspect the actual installed receipt and full publication after the
    // syscall, including when either acknowledgement was lost.
    let installed = super::same_name(dir, &name, &done);
    if installed
        && call.still_selects(publication)
        && (durable || super::super::sync_directory(switch_dir))
    {
        let _ = super::super::unlink_if_same(dir, &temp, &open);
        #[cfg(test)]
        crate::converge::caller_journal::pause_publication(
            "SIM_WORLD_NATIVE_PAUSE_FIRST_DONE",
            "first-done",
        );
        let _ = super::super::unlink_if_same(dir, &name, &done);
        return true;
    }
    if exchanged.is_err() && super::same_name(dir, &name, &open) {
        let _ = super::super::unlink_if_same(dir, &temp, &done);
        return false;
    }
    // Either namespace can survive an unconfirmed exchange. Making both
    // inodes open leaves either layout pending without a directory rollback.
    if super::rewrite_fd(&mut done, &pending) {
        let _ = super::super::unlink_if_same(dir, &temp, &open);
        let _ = super::super::unlink_if_same(dir, &temp, &done);
    } else {
        // Keep the original open body for recovery if the done inode
        // cannot be rewritten. A durable unreadable inode vetoes credit
        // in either namespace while the original is restored.
        let hidden =
            rustix::fs::fchmod(&done, Mode::empty()).is_ok() && super::super::sync_file(&done);
        if super::same_name(dir, &temp, &open)
            && rustix::fs::renameat(dir, temp.as_str(), dir, name.as_str()).is_ok()
            && super::super::sync_directory(dir)
        {
            return false;
        }
        if !hidden {
            let _ = super::hold::pin_same(dir, kind, case);
        }
    }
    false
}

#[cfg(test)]
fn test_directory(dir: &File, flag: &str) -> Option<File> {
    std::env::var_os(flag)?;
    // Linux permits relative namespace operations on O_PATH but rejects
    // fsync on the same descriptor with EBADF.
    Some(File::from(
        openat(dir, ".", OFlags::PATH | OFlags::CLOEXEC, Mode::empty())
            .expect("open directory path descriptor"),
    ))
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

#[cfg(test)]
pub(super) fn drop_primary(dir: &File) {
    use rustix::fs::unlinkat;
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_PRIMARY").is_none() {
        return;
    }
    let _ = unlinkat(dir, "head", AtFlags::empty());
    let _ = unlinkat(dir, "seal", AtFlags::empty());
}
