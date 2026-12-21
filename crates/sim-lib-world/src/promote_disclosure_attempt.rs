// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One ref-update attempt stored beside its disclosure.
//!
//! The file names the destination, the admitted id, and the candidate.
//! A recorded start or a confirmed refusal removes that file only when
//! its text is still the identity this caller stored. A lost status
//! or a missing start file leaves it, and a later disclosure that
//! finds it reports no effect and writes nothing.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

pub(super) fn hold(root: &Path, destination: &str, admitted: &str, candidate: &str) -> bool {
    let path = root.join("attempt");
    let body = identity(destination, admitted, candidate);
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    if file.write_all(body.as_bytes()).is_err() {
        drop(file);
        let _ = fs::remove_file(&path);
        return false;
    }
    true
}

/// Removes the attempt file only when it still names this caller's update.
pub(super) fn release_matching(root: &Path, destination: &str, admitted: &str, candidate: &str) {
    let path = root.join("attempt");
    let Ok(meta) = fs::symlink_metadata(&path) else {
        return;
    };
    if meta.is_dir() || meta.file_type().is_symlink() {
        return;
    }
    let body = identity(destination, admitted, candidate);
    if fs::read(&path).is_ok_and(|bytes| bytes == body.as_bytes()) {
        let _ = fs::remove_file(&path);
    }
}

fn identity(destination: &str, admitted: &str, candidate: &str) -> String {
    format!("{destination}\n{admitted}\n{candidate}\n")
}

pub(super) fn held(root: &Path) -> bool {
    match fs::symlink_metadata(root.join("attempt")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
        Ok(_) => true,
    }
}
