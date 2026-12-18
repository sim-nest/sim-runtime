// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One executable lookup chooses the installed extract or the harness crate.

use std::io;
use std::path::{Path, PathBuf};

use sim_kernel::Datum;

pub(super) fn command_datum(
    known: bool,
    in_bin: bool,
    installed: Option<&Path>,
    manifest: &Path,
) -> Datum {
    if !known {
        return super::gap("absent");
    }
    if !in_bin {
        return super::record(manifest);
    }
    match installed {
        Some(path) => super::record(path),
        None => super::gap("absent"),
    }
}

pub(super) fn flags(exe: &io::Result<PathBuf>) -> (bool, bool) {
    let Ok(path) = exe else {
        return (false, false);
    };
    let Some(bin) = path.parent() else {
        return (true, false);
    };
    if bin.file_name().and_then(|name| name.to_str()) == Some("bin") && bin.parent().is_some() {
        (true, true)
    } else {
        (true, false)
    }
}

pub(super) fn command_from_exe(
    exe: &io::Result<PathBuf>,
    installed: Option<&Path>,
    manifest: &Path,
) -> Datum {
    let (known, in_bin) = flags(exe);
    command_datum(known, in_bin, installed, manifest)
}

pub(super) fn compiled_from(exe: &io::Result<PathBuf>) -> Result<Datum, crate::WorldError> {
    let installed = crate::completion::installed_from_exe(exe);
    let datum = command_from_exe(
        exe,
        installed.as_deref(),
        Path::new(env!("CARGO_MANIFEST_DIR")),
    );
    crate::stage_one::note_if_open(datum)
}
