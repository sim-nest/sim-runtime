// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Succession owner record and the stage-one occurrence it binds.
//!
//! The owner renders the record this command produced, keeps those bytes,
//! and bonds stage one to their digest. A host line appended after the
//! guest exits is not part of the record. A caller-chosen occurrence is
//! not this digest.

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::WorldError;

pub(crate) fn begin_retention() -> Result<Datum, WorldError> {
    if !crate::stage_one::begin_succession() {
        return Err(WorldError::Qualification("succession-record".to_owned()));
    }
    Ok(Datum::Node {
        tag: Symbol::qualified("world", "succession-open-v1"),
        fields: Vec::new(),
    })
}

pub(crate) fn retain_and_bind(export: &str, change: &str) -> Result<Datum, WorldError> {
    let record = super::run(export, change)?;
    let Some(text) = crate::stage_one::publish_succession(&record) else {
        return Err(WorldError::Qualification("succession-record".to_owned()));
    };
    crate::stage_one::execute_for(&occurrence_of(&text))?;
    Ok(record)
}

pub(crate) fn occurrence_of(text: &str) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(text.as_bytes()) {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}
