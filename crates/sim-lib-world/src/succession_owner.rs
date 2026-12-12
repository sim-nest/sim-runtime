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
use sim_kernel::Datum;

use crate::WorldError;
use crate::command_steps;

pub(crate) fn retain_and_bind(export: &str, change: &str) -> Result<Datum, WorldError> {
    let record = super::run(export, change)?;
    let text = format!(
        "WORLD_VERSION {}\n{}\n",
        env!("CARGO_PKG_VERSION"),
        command_steps::render(&record)
    );
    if !crate::stage_one::write_succession(&text) {
        return Err(WorldError::Qualification("succession-record".to_owned()));
    }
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
