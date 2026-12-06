// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sealed payload and the previous sealed copy.
//!
//! A publication keeps the ledger, head, and seal that name the current
//! install until the next seal is durable. The copy stays readable when a
//! later write replaces the primary names and then fails.

use std::fs::File;
use std::io::{Read, Write};

use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, fstat, openat, renameat_with, statat};

const PRIMARY: (&str, &str, &str) = ("ledger", "head", "seal");
const BAK: (&str, &str, &str) = ("ledger.bak", "head.bak", "seal.bak");

pub(super) struct Prior {
    pub(super) bytes: Vec<u8>,
    pub(super) laws: Vec<String>,
}

pub(super) fn prior(dir: &File, lock: &File) -> Option<Prior> {
    if let Some(bytes) = sealed(dir, lock, PRIMARY) {
        return prior_from(bytes);
    }
    if sealed(dir, lock, BAK).is_some()
        && restore(dir, lock)
        && let Some(bytes) = sealed(dir, lock, PRIMARY)
    {
        return prior_from(bytes);
    }
    match super::read_ledger(dir)? {
        super::LedgerRead::Absent if receipts_absent(dir) => Some(Prior {
            bytes: Vec::new(),
            laws: Vec::new(),
        }),
        super::LedgerRead::Present(bytes) if super::head::parse(&bytes).is_some() => Some(Prior {
            bytes,
            laws: Vec::new(),
        }),
        super::LedgerRead::Absent | super::LedgerRead::Present(_) => None,
    }
}

pub(super) fn hold(dir: &File, lock: &File) -> bool {
    if sealed(dir, lock, PRIMARY).is_none() {
        return true;
    }
    copy_name(dir, PRIMARY.0, BAK.0)
        && copy_name(dir, PRIMARY.1, BAK.1)
        && copy_name(dir, PRIMARY.2, BAK.2)
        && super::sync_directory(dir)
}

pub(super) fn laws(dir: &File, lock: &File) -> Option<Vec<String>> {
    if !super::sync_directory(dir) {
        return None;
    }
    let bytes = sealed(dir, lock, PRIMARY).or_else(|| sealed(dir, lock, BAK))?;
    let parsed = super::head::parse(&bytes)?;
    super::lock_bound(dir, lock).then_some(parsed.laws)
}

pub(super) fn primary_sealed(dir: &File, lock: &File) -> bool {
    sealed(dir, lock, PRIMARY).is_some()
}

pub(super) fn restore(dir: &File, lock: &File) -> bool {
    if sealed(dir, lock, PRIMARY).is_some() {
        return true;
    }
    if sealed(dir, lock, BAK).is_none() {
        return false;
    }
    copy_name(dir, BAK.0, PRIMARY.0)
        && copy_name(dir, BAK.1, PRIMARY.1)
        && copy_name(dir, BAK.2, PRIMARY.2)
        && super::sync_directory(dir)
        && sealed(dir, lock, PRIMARY).is_some()
}

fn prior_from(bytes: Vec<u8>) -> Option<Prior> {
    let laws = super::head::parse(&bytes)?.laws;
    Some(Prior { bytes, laws })
}

fn sealed(dir: &File, lock: &File, names: (&str, &str, &str)) -> Option<Vec<u8>> {
    let bytes = read_name(dir, names.0)?;
    let head = super::head::read_receipt(dir, names.1)?;
    let seal = super::head::read_receipt(dir, names.2)?;
    if head != seal || head != super::head::digest_of(&bytes) {
        return None;
    }
    let parsed = super::head::parse(&bytes)?;
    super::head::matches_lock(lock, parsed.dev, parsed.ino, &parsed.generation).then_some(bytes)
}

fn receipts_absent(dir: &File) -> bool {
    [PRIMARY.1, PRIMARY.2, BAK.0, BAK.1, BAK.2]
        .into_iter()
        .all(|name| {
            matches!(
                statat(dir, name, AtFlags::SYMLINK_NOFOLLOW),
                Err(rustix::io::Errno::NOENT)
            )
        })
}

fn copy_name(dir: &File, from: &str, to: &str) -> bool {
    let Some(bytes) = read_name(dir, from) else {
        return false;
    };
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return false;
    };
    if file.write_all(&bytes).is_err() || !super::sync_file(&file) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if renameat_with(dir, temp.as_str(), dir, to, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    true
}

fn read_name(dir: &File, name: &str) -> Option<Vec<u8>> {
    let file = File::from(
        openat(
            dir,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .ok()?,
    );
    let stat = fstat(&file).ok()?;
    if !super::private_file(&stat) || stat.st_size < 0 || stat.st_size as u64 > super::LEDGER_LIMIT
    {
        return None;
    }
    if !super::sync_file(&file) {
        return None;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    let mut owned = file.try_clone().ok()?;
    owned.read_exact(&mut bytes).ok()?;
    Some(bytes)
}
