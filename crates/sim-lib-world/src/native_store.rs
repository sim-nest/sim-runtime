// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Durable committed cases for a later process.
//!
//! A converged law, a recovery, and a native delivery record their commit
//! under the native state directory. A later process observes that file and
//! does not run the law again. An early native case writes nothing. Tests
//! without `SIM_WORLD_NATIVE_DIR` keep process memory. A production process
//! with no home directory does not report retention.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::{FlockOperation, Mode, OFlags, flock, fsync, open};

const MARKER: &[u8] = b"committed\n";

enum Place {
    MemoryOnly,
    Unavailable,
    Dir(PathBuf),
}

/// Records one committed case.
///
/// Returns false when the case is not a published law, the directory is not
/// private, or the record cannot be flushed. The caller then reports that
/// the case was not retained and does not keep the process slot.
pub(crate) fn note_committed(kind: &str, case: &str) -> bool {
    note_at(place(), kind, case)
}

fn note_at(place: Place, kind: &str, case: &str) -> bool {
    if !law(kind, case) {
        return false;
    }
    match place {
        Place::MemoryOnly => true,
        Place::Unavailable => false,
        Place::Dir(dir) => retain(&dir, kind, case),
    }
}

/// Reports whether a different published law of this kind is committed.
pub(crate) fn other_committed(kind: &str, case: &str) -> bool {
    if !token(kind) || !token(case) {
        return false;
    }
    let Place::Dir(dir) = place() else {
        return false;
    };
    let Some(_lock) = read_lock(&dir) else {
        return false;
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return false;
    };
    let prefix = format!("{kind}-");
    entries.flatten().any(|entry| {
        let Some(name) = entry.file_name().into_string().ok() else {
            return false;
        };
        let Some(found) = name.strip_prefix(&prefix) else {
            return false;
        };
        found != case && law(kind, found) && file_ok(&entry.path())
    })
}

/// Reports whether this exact published law is committed on disk.
pub(crate) fn has_committed(kind: &str, case: &str) -> bool {
    if !law(kind, case) {
        return false;
    }
    let Place::Dir(dir) = place() else {
        return false;
    };
    let Some(_lock) = read_lock(&dir) else {
        return false;
    };
    file_ok(&dir.join(format!("{kind}-{case}")))
}

fn place() -> Place {
    place_from(
        std::env::var_os("SIM_WORLD_NATIVE_DIR").as_deref(),
        std::env::var_os("HOME").as_deref(),
        cfg!(test),
    )
}

fn place_from(explicit: Option<&OsStr>, home: Option<&OsStr>, memory_only: bool) -> Place {
    if let Some(value) = explicit.filter(|value| !value.is_empty()) {
        return Place::Dir(PathBuf::from(value));
    }
    if memory_only {
        return Place::MemoryOnly;
    }
    match home {
        Some(value) if !value.is_empty() => {
            let mut path = PathBuf::from(value);
            path.extend([".local", "state", "sim", "world-native"]);
            Place::Dir(path)
        }
        _ => Place::Unavailable,
    }
}

fn law(kind: &str, case: &str) -> bool {
    match kind {
        "converge" => matches!(
            case,
            "preserve" | "invalidate" | "oscillate" | "parallel" | "honest"
        ),
        "recover" => matches!(case, "stop" | "admit" | "descent" | "image" | "plan"),
        "deliver" => case == "native",
        _ => false,
    }
}

fn token(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z'))
        && value.len() <= 32
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn retain(dir: &Path, kind: &str, case: &str) -> bool {
    if !prepare(dir) {
        return false;
    }
    let Some(_lock) = write_lock(dir) else {
        return false;
    };
    if !directory_ok(dir) {
        return false;
    }
    let path = dir.join(format!("{kind}-{case}"));
    if file_ok(&path) {
        return true;
    }
    let temporary = dir.join(format!(
        ".{kind}-{case}.{}.{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    if !write_marker(&temporary) {
        let _ = fs::remove_file(&temporary);
        return false;
    }
    if fs::rename(&temporary, &path).is_err() {
        let _ = fs::remove_file(&temporary);
        return false;
    }
    if sync_dir(dir) && file_ok(&path) {
        return true;
    }
    let _ = fs::remove_file(&path);
    if sync_dir(dir) && !file_ok(&path) {
        return false;
    }
    file_ok(&path)
}

fn prepare(dir: &Path) -> bool {
    if !dir.exists() {
        let mut builder = DirBuilder::new();
        builder.mode(0o700).recursive(true);
        if builder.create(dir).is_err() {
            return false;
        }
    }
    directory_ok(dir)
}

fn directory_ok(dir: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(dir) else {
        return false;
    };
    metadata.is_dir()
        && !metadata.file_type().is_symlink()
        && metadata.permissions().mode() & 0o022 == 0
}

fn read_lock(dir: &Path) -> Option<File> {
    held_lock(dir, FlockOperation::LockShared)
}

fn write_lock(dir: &Path) -> Option<File> {
    held_lock(dir, FlockOperation::LockExclusive)
}

fn held_lock(dir: &Path, operation: FlockOperation) -> Option<File> {
    if !directory_ok(dir) {
        return None;
    }
    let path = dir.join(".lock");
    let file = File::from(
        open(
            &path,
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .ok()?,
    );
    flock(&file, operation).ok()?;
    if !directory_ok(dir) || !lock_ok(&path) {
        return None;
    }
    Some(file)
}

fn lock_ok(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    metadata.is_file()
        && !metadata.file_type().is_symlink()
        && metadata.permissions().mode() & 0o022 == 0
}

fn write_marker(path: &Path) -> bool {
    let Ok(file) = open(
        path,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    ) else {
        return false;
    };
    let mut file = File::from(file);
    file.write_all(MARKER).is_ok() && file.sync_all().is_ok()
}

fn sync_dir(dir: &Path) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SYNC").is_some() {
        return false;
    }
    let Ok(file) = open(
        dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    fsync(&file).is_ok()
}

fn file_ok(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.permissions().mode() & 0o022 != 0
    {
        return false;
    }
    let Ok(file) = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let mut buf = Vec::new();
    File::from(file).read_to_end(&mut buf).is_ok() && buf == MARKER
}

#[cfg(test)]
#[path = "native_store_tests.rs"]
mod tests;
