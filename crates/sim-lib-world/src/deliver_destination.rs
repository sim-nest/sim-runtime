// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One local read of a selected delivery destination.
//!
//! The read compares the file named by the observed body with that body.
//! It reports whether those bytes match. It does not copy the file, the
//! directory, or a dispatch count above zero into the record.

use std::fs;
use std::io;
use std::path::{Component, Path};

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

/// Reads `root/observed` for one `provider/<name>` selector.
///
/// A missing file is unmatched. A path that leaves `root` is refused.
/// The record names the selector and the observed body, not the path.
///
/// # Errors
///
/// Returns an error when the selector or observed body is not one local
/// segment, or when the directory cannot be contained.
pub(crate) fn read_local_destination(
    root: &str,
    selector: &str,
    observed: &str,
) -> Result<Datum, WorldError> {
    if !valid_selector(selector) || !valid_segment(observed) {
        return Err(refused());
    }
    let canonical = Path::new(root).canonicalize().map_err(|_| refused())?;
    if !canonical.is_dir() {
        return Err(refused());
    }
    let file = canonical.join(observed);
    if file.parent() != Some(canonical.as_path()) {
        return Err(refused());
    }
    let matched = match fs::read(&file) {
        Ok(bytes) => {
            let resolved = file.canonicalize().map_err(|_| refused())?;
            if !stays_inside(&canonical, &resolved) {
                return Err(refused());
            }
            bytes == observed.as_bytes()
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(_) => return Err(refused()),
    };
    Ok(observation(matched, observed, selector))
}

fn observation(matched: bool, observed: &str, selector: &str) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "deliver-observation-v1"),
        fields: vec![
            (Symbol::new("dispatches"), query::count_datum(0)),
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("matched"), Datum::Bool(matched)),
            (Symbol::new("observed"), Datum::String(observed.to_owned())),
            (Symbol::new("selector"), Datum::String(selector.to_owned())),
        ],
    }
}

fn stays_inside(root: &Path, file: &Path) -> bool {
    file.starts_with(root)
        && file != root
        && !file
            .components()
            .any(|component| component == Component::ParentDir)
}

fn valid_selector(value: &str) -> bool {
    let Some(name) = value.strip_prefix("provider/") else {
        return false;
    };
    !name.contains('/') && valid_segment(name)
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
        && !value.contains('\0')
        && value.chars().all(|ch| !ch.is_whitespace())
}

fn refused() -> WorldError {
    WorldError::Qualification("delivery destination is not a local observation".to_owned())
}
