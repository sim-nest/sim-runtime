// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One ref-update attempt stored beside its disclosure.
//!
//! The file names the destination, the admitted id, and the candidate.
//! A recorded start or a confirmed refusal removes it. A lost status
//! or a missing start file leaves it, and a later disclosure that
//! finds it reports no effect and writes nothing.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

pub(super) fn hold(root: &Path, destination: &str, admitted: &str, candidate: &str) -> bool {
    let path = root.join("attempt");
    let body = format!("{destination}\n{admitted}\n{candidate}\n");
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

pub(super) fn release(root: &Path) {
    let path = root.join("attempt");
    if fs::symlink_metadata(&path).is_ok_and(|meta| !meta.is_dir()) {
        let _ = fs::remove_file(&path);
    }
}

pub(super) fn held(root: &Path) -> bool {
    match fs::symlink_metadata(root.join("attempt")) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
        Ok(_) => true,
    }
}
