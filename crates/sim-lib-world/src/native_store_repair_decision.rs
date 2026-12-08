// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The one decision that authorizes zero work.
//!
//! That decision is the synced head matching the synced ledger and the
//! current lock. Finish compares the head and seal inodes noted at that
//! commit. It does not read their bytes again. Cleanup reads the primary
//! ledger once and classifies that seal from the same bytes. A match or
//! an unreadable seal keeps the open record. A verified absence can
//! remove it when the backup names the law. A missed ledger read does
//! not read again. It removes the open record only when the primary head
//! still names that backup and the primary seal can be read.

use std::cell::RefCell;
use std::fs::File;

use rustix::fs::{AtFlags, Mode, OFlags, fstat, openat, statat};
use rustix::io::Errno;

const NAMES: [&str; 6] = [
    "ledger",
    "head",
    "seal",
    "ledger.bak",
    "head.bak",
    "seal.bak",
];

#[derive(Clone, Copy)]
struct Id {
    dev: u64,
    ino: u64,
    size: i64,
}

pub(super) struct Snap {
    files: [Option<Id>; 6],
    marker: Option<Id>,
}

struct Note {
    head_file: File,
    seal_file: File,
    backup: bool,
    lock_dev: u64,
    lock_ino: u64,
    generation: String,
}

thread_local! {
    static NOTED: RefCell<Option<Note>> = const { RefCell::new(None) };
}

pub(super) fn clear() {
    NOTED.with(|cell| *cell.borrow_mut() = None);
}

pub(super) fn snap(dir: &File, marker: &str) -> Option<Snap> {
    let mut files = [None, None, None, None, None, None];
    for (slot, name) in files.iter_mut().zip(NAMES) {
        *slot = one(dir, name)?;
    }
    Some(Snap {
        files,
        marker: one(dir, marker)?,
    })
}

pub(super) fn drop_unsynced_open(dir: &File, kind: &str, case: &str, id: u64, before: &Snap) {
    let line = format!("{kind}-{case}");
    let Some(after) = snap(dir, &line) else {
        return;
    };
    if !same_snap(before, &after) {
        return;
    }
    unlink_open(dir, kind, case, id);
}

enum Look {
    Committed,
    Absent,
    Unreadable,
    Miss,
}

fn primary_look(dir: &File, lock: &File) -> Look {
    let Some(bytes) = super::super::stage::entry_bytes(dir) else {
        return Look::Miss;
    };
    match super::super::stage::seal_known(dir, lock, super::super::stage::PRIMARY, &bytes) {
        super::super::stage::Seal::Match(_) => Look::Committed,
        super::super::stage::Seal::Absent => Look::Absent,
        super::super::stage::Seal::Unreadable => Look::Unreadable,
    }
}

fn primary_seal_unreadable(dir: &File) -> bool {
    matches!(
        super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.2),
        Err(super::super::stage::Seal::Unreadable)
    )
}

fn primary_head_names_backup(dir: &File) -> bool {
    matches!(
        (
            super::super::stage::receipt_hex(dir, super::super::stage::PRIMARY.1),
            super::super::stage::receipt_hex(dir, super::super::stage::BAK.1),
        ),
        (Ok(primary), Ok(backup)) if primary == backup
    )
}

pub(super) fn undo_open(dir: &File, lock: &File, kind: &str, case: &str, id: u64, before: &Snap) {
    let line = format!("{kind}-{case}");
    let Some(after) = snap(dir, &line) else {
        return;
    };
    if !same_snap(before, &after) {
        return;
    }
    match primary_look(dir, lock) {
        Look::Committed | Look::Unreadable => return,
        Look::Absent => {}
        Look::Miss => {
            if !primary_head_names_backup(dir) || primary_seal_unreadable(dir) {
                return;
            }
        }
    }
    let super::super::stage::Seal::Match(bytes) =
        super::super::stage::seal_of(dir, lock, super::super::stage::BAK)
    else {
        return;
    };
    let Some(parsed) = super::super::head::parse(&bytes) else {
        return;
    };
    if !parsed.laws.iter().any(|law| law == &line) {
        return;
    }
    unlink_open(dir, kind, case, id);
}

#[cfg(test)]
pub(super) fn cleanup_ledger_miss() -> bool {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SEEN: AtomicUsize = AtomicUsize::new(0);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_CLEANUP_LEDGER").is_some()
        && SEEN.fetch_add(1, Ordering::Relaxed) == 1
}

fn unlink_open(dir: &File, kind: &str, case: &str, id: u64) {
    let name = super::record_name(kind, case);
    let expected = format!("open {id}\n");
    let Ok(fd) = openat(
        dir,
        name.as_str(),
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return;
    };
    let file = File::from(fd);
    let Some(bytes) = super::read_limited(&file, 32) else {
        return;
    };
    if bytes != expected.as_bytes() {
        return;
    }
    if super::super::unlink_if_same(dir, &name, &file) {
        let _ = super::super::sync_directory(dir);
    }
}

pub(super) fn remember(dir: &File, lock: &File) -> bool {
    if note_pair(dir, lock, "head", "seal", false) {
        return true;
    }
    if primary_seal_absent(dir) {
        return note_pair(dir, lock, "head.bak", "seal.bak", true);
    }
    false
}

fn note_pair(dir: &File, lock: &File, head_name: &str, seal_name: &str, backup: bool) -> bool {
    let Some(head_file) = open_receipt(dir, head_name) else {
        return false;
    };
    let Some(seal_file) = open_receipt(dir, seal_name) else {
        return false;
    };
    let Ok(locked) = fstat(lock) else {
        return false;
    };
    let Some(generation) = super::super::head::generation(lock) else {
        return false;
    };
    NOTED.with(|cell| {
        *cell.borrow_mut() = Some(Note {
            head_file,
            seal_file,
            backup,
            lock_dev: locked.st_dev,
            lock_ino: locked.st_ino,
            generation,
        });
    });
    true
}

fn open_receipt(dir: &File, name: &str) -> Option<File> {
    let fd = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let file = File::from(fd);
    let stat = fstat(&file).ok()?;
    if !super::super::private_file(&stat) || stat.st_size != 72 {
        return None;
    }
    let named = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
    (named.st_dev == stat.st_dev && named.st_ino == stat.st_ino).then_some(file)
}

fn primary_seal_absent(dir: &File) -> bool {
    matches!(
        statat(dir, "seal", AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    )
}

pub(super) fn same(dir: &File, lock: &File) -> bool {
    #[cfg(test)]
    super::super::stage::arm_receipt_reopen_fail();
    NOTED.with(|cell| {
        let borrowed = cell.borrow();
        let Some(note) = borrowed.as_ref() else {
            return false;
        };
        same_held(dir, lock, note)
    })
}

fn same_held(dir: &File, lock: &File, note: &Note) -> bool {
    if note.backup && receipt(dir, "head").is_none() {
        return false;
    }
    let (head_name, seal_name) = if note.backup {
        ("head.bak", "seal.bak")
    } else {
        ("head", "seal")
    };
    let Some(head) = receipt(dir, head_name) else {
        return false;
    };
    let Some(seal) = receipt(dir, seal_name) else {
        return false;
    };
    let Ok(held_head) = fstat(&note.head_file) else {
        return false;
    };
    let Ok(held_seal) = fstat(&note.seal_file) else {
        return false;
    };
    if head.dev != held_head.st_dev
        || head.ino != held_head.st_ino
        || seal.dev != held_seal.st_dev
        || seal.ino != held_seal.st_ino
        || !super::super::private_file(&held_head)
        || !super::super::private_file(&held_seal)
        || held_head.st_size != 72
        || held_seal.st_size != 72
    {
        return false;
    }
    let Ok(locked) = fstat(lock) else {
        return false;
    };
    locked.st_dev == note.lock_dev
        && locked.st_ino == note.lock_ino
        && super::super::head::generation(lock).as_deref() == Some(note.generation.as_str())
}

#[cfg(test)]
pub(super) fn hold_finish() {
    if std::env::var_os("SIM_WORLD_NATIVE_HOLD_FINISH").is_none() {
        return;
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    if ONCE.swap(true, Ordering::SeqCst) {
        return;
    }
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let _ = std::fs::write(root.join("hold-finish-arrived"), b"1\n");
    let started = std::time::Instant::now();
    loop {
        if root.join("hold-finish-release").exists() {
            break;
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            panic!("hold finish timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn one(dir: &File, name: &str) -> Option<Option<Id>> {
    match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Some(None),
        Err(_) => None,
        Ok(stat) => Some(Some(Id {
            dev: stat.st_dev,
            ino: stat.st_ino,
            size: stat.st_size,
        })),
    }
}

fn receipt(dir: &File, name: &str) -> Option<Id> {
    let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
    if !super::super::private_file(&stat) || stat.st_size != 72 {
        return None;
    }
    Some(Id {
        dev: stat.st_dev,
        ino: stat.st_ino,
        size: stat.st_size,
    })
}

fn same_id(before: &Option<Id>, after: &Option<Id>) -> bool {
    match (before, after) {
        (None, None) => true,
        (Some(before), Some(after)) => {
            before.dev == after.dev && before.ino == after.ino && before.size == after.size
        }
        _ => false,
    }
}

fn same_snap(left: &Snap, right: &Snap) -> bool {
    same_id(&left.marker, &right.marker)
        && left
            .files
            .iter()
            .zip(right.files.iter())
            .all(|(before, after)| same_id(before, after))
}
