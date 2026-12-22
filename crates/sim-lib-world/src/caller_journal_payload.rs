// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The original bytes of one committed delivery.
//!
//! The file is written only after the journal head names that delivery.
//! A missing file stays missing. Recovery reads it back in a later process.

use std::fs;

pub(crate) fn store_payload(kind: &str, case: &str, change: Option<&str>, bytes: &[u8]) -> bool {
    let super::Bind::Directory(root) = super::bind() else {
        return false;
    };
    if !super::owns_in(&root, kind, case, change) {
        return false;
    }
    let path = super::operation_dir(&root, kind, case, change).join("original");
    if path.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
        return false;
    }
    fs::write(path, bytes).is_ok()
}

/// Stores the original bytes for a delivery whose publish already
/// committed. The caller holds the commit proof (a successful publish
/// return), so the ownership observation is not re-gated here: during a
/// held publication the head may not yet be observable, and gating on it
/// would lose the payload for a committed delivery.
pub(crate) fn store_payload_committed(
    kind: &str,
    case: &str,
    change: Option<&str>,
    bytes: &[u8],
) -> bool {
    let super::Bind::Directory(root) = super::bind() else {
        return false;
    };
    let path = super::operation_dir(&root, kind, case, change).join("original");
    if path.symlink_metadata().is_ok_and(|meta| !meta.is_file()) {
        return false;
    }
    fs::write(path, bytes).is_ok()
}

pub(crate) fn load_payload(kind: &str, case: &str, change: Option<&str>) -> Option<Vec<u8>> {
    let super::Bind::Directory(root) = super::bind() else {
        return None;
    };
    if !super::owns_in(&root, kind, case, change) {
        return None;
    }
    let path = super::operation_dir(&root, kind, case, change).join("original");
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    fs::read(path).ok()
}
