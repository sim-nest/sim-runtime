// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Primary seal classification and a backup of the committed delivery.
//!
//! A backup is readable while the primary head still names it. A head
//! published before its seal leaves that prior seal in place, and the
//! backup stays readable. An unreadable primary seal is not a backup.

use std::cell::RefCell;
use std::fs::File;

use super::Seal;

struct Minted {
    dev: u64,
    ino: u64,
    id: String,
}

thread_local! {
    static MINTED: RefCell<Option<Minted>> = const { RefCell::new(None) };
}

pub(in super::super) fn note_minted(lock: &File, written: &str) -> bool {
    #[cfg(test)]
    swap_minted_id(lock);
    let Ok(stat) = rustix::fs::fstat(lock) else {
        return false;
    };
    let super::super::head::GenerationRead::Ready(id) = super::super::head::read_generation(lock)
    else {
        return false;
    };
    if id != written {
        return false;
    }
    MINTED.with(|cell| {
        *cell.borrow_mut() = Some(Minted {
            dev: stat.st_dev,
            ino: stat.st_ino,
            id,
        });
    });
    true
}

fn minted_here(lock: &File) -> bool {
    let Ok(stat) = rustix::fs::fstat(lock) else {
        return false;
    };
    let super::super::head::GenerationRead::Ready(id) = super::super::head::read_generation(lock)
    else {
        return false;
    };
    MINTED.with(|cell| {
        cell.borrow().as_ref().is_some_and(|minted| {
            minted.dev == stat.st_dev && minted.ino == stat.st_ino && minted.id == id
        })
    })
}

#[cfg(test)]
fn swap_minted_id(lock: &File) {
    if std::env::var_os("SIM_WORLD_NATIVE_SWAP_MINTED_ID").is_none() {
        return;
    }
    let other = format!("{}\n", "c".repeat(64));
    let Ok(mut file) = lock.try_clone() else {
        return;
    };
    use std::io::{Seek, SeekFrom, Write};
    let _ = file.seek(SeekFrom::Start(0)).is_ok()
        && file.set_len(0).is_ok()
        && file.write_all(other.as_bytes()).is_ok();
}

pub(in super::super) fn name_minted(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    bytes: &[u8],
) -> super::super::commit::LinePublish {
    if !minted_here(lock) {
        return super::super::commit::LinePublish::Standing;
    }
    let Some(saved) = super::stage_beside(dir, bytes) else {
        return super::super::commit::LinePublish::Failed;
    };
    crate::converge::caller_journal::remember(
        kind,
        case,
        &saved,
        &super::super::head::digest_of(bytes),
    );
    super::super::commit::LinePublish::Standing
}

pub(super) fn backup_ledger_matches(dir: &File, bytes: &[u8]) -> bool {
    matches!(super::read_body(dir, super::BAK.0), super::Body::Bytes(saved) if saved == bytes)
}

pub(super) fn witnessed(dir: &File, lock: &File) -> Option<Vec<u8>> {
    if matches!(
        super::receipt_hex(dir, super::PRIMARY.2),
        Err(Seal::Unreadable)
    ) {
        return None;
    }
    let Seal::Match(bytes) = super::seal_of(dir, lock, super::BAK) else {
        return None;
    };
    let (Ok(primary_head), Ok(backup_head)) = (
        super::receipt_hex(dir, super::PRIMARY.1),
        super::receipt_hex(dir, super::BAK.1),
    ) else {
        return None;
    };
    if primary_head == backup_head {
        return Some(bytes);
    }
    let (Ok(primary_seal), Ok(backup_seal)) = (
        super::receipt_hex(dir, super::PRIMARY.2),
        super::receipt_hex(dir, super::BAK.2),
    ) else {
        return None;
    };
    (primary_seal == backup_seal).then_some(bytes)
}

pub(in super::super) fn seal_known(
    dir: &File,
    lock: &File,
    names: (&str, &str, &str),
    bytes: &[u8],
) -> Seal {
    let head = match super::receipt_hex(dir, names.1) {
        Ok(text) => text,
        Err(Seal::Absent) => {
            return match super::receipt_hex(dir, names.2) {
                Err(Seal::Unreadable) => Seal::Unreadable,
                _ => Seal::Absent,
            };
        }
        Err(state) => return state,
    };
    let seal = match super::receipt_hex(dir, names.2) {
        Ok(text) => text,
        Err(state) => return state,
    };
    if head != seal || head != super::super::head::digest_of(bytes) {
        return Seal::Absent;
    }
    let Some(parsed) = super::super::head::parse(bytes) else {
        return Seal::Absent;
    };
    match super::super::head::match_lock(lock, parsed.dev, parsed.ino, &parsed.generation) {
        super::super::head::LockMatch::Yes => Seal::Match(bytes.to_vec()),
        super::super::head::LockMatch::No | super::super::head::LockMatch::Different => {
            Seal::Absent
        }
        super::super::head::LockMatch::Unreadable => Seal::Unreadable,
    }
}

pub(super) fn read_prior(dir: &File, lock: &File) -> Option<super::Prior> {
    let entry = super::entry_bytes(dir)?;
    match super::seal_of(dir, lock, super::PRIMARY) {
        super::Seal::Unreadable => return None,
        super::Seal::Match(bytes) => {
            let laws = super::super::head::parse(&bytes)?.laws;
            #[cfg(test)]
            super::arm_later_primary();
            return Some(super::Prior {
                bytes,
                laws,
                sealed: true,
            });
        }
        super::Seal::Absent => {}
    }
    match super::seal_of(dir, lock, super::BAK) {
        super::Seal::Unreadable => return None,
        super::Seal::Match(bytes) => {
            if !entry.is_empty() && super::super::head::parse(&entry).is_none() {
                return None;
            }
            let laws = super::super::head::parse(&bytes)?.laws;
            return Some(super::Prior {
                bytes: entry,
                laws,
                sealed: true,
            });
        }
        super::Seal::Absent => {}
    }
    if entry.is_empty() {
        return super::receipts_absent(dir).then_some(super::Prior {
            bytes: Vec::new(),
            laws: Vec::new(),
            sealed: false,
        });
    }
    let parsed = super::super::head::parse(&entry)?;
    let matched = super::super::head::match_lock(lock, parsed.dev, parsed.ino, &parsed.generation);
    let fresh_lock =
        matches!(matched, super::super::head::LockMatch::Different) && minted_here(lock);
    if !matches!(matched, super::super::head::LockMatch::Yes) && !fresh_lock {
        return None;
    }
    Some(super::Prior {
        bytes: entry,
        laws: Vec::new(),
        sealed: false,
    })
}

#[cfg(test)]
pub(super) fn backup_receipt_blocked(name: &str) -> bool {
    name == "head.bak" && std::env::var_os("SIM_WORLD_NATIVE_FAIL_BACKUP_RECEIPT").is_some()
}
