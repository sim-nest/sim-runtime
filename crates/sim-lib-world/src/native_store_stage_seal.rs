// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Primary seal classification and a backup the primary head still names.

use std::fs::File;

use super::Seal;

pub(super) fn witnessed(dir: &File, lock: &File) -> Option<Vec<u8>> {
    let Seal::Match(bytes) = super::seal_of(dir, lock, super::BAK) else {
        return None;
    };
    match (
        super::receipt_hex(dir, super::PRIMARY.1),
        super::receipt_hex(dir, super::BAK.1),
    ) {
        (Ok(primary), Ok(backup)) if primary == backup => Some(bytes),
        _ => None,
    }
}

pub(in super::super) fn seal_known(
    dir: &File,
    lock: &File,
    names: (&str, &str, &str),
    bytes: &[u8],
) -> Seal {
    let head = match super::receipt_hex(dir, names.1) {
        Ok(text) => text,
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
