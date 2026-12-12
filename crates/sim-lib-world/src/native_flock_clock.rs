// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Intervals measured while one native store exclusive flock is held.
//!
//! The clock starts when `flock` returns and runs through release. The
//! first sample includes the sync performed while that same flock is held.
//! The second sample is the remaining hold, including a caller pause.
//! The third sample is the release.

use std::fs::File;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{AtFlags, FlockOperation, Mode, OFlags, fchmod, flock, fstat, openat, statat};

use crate::WorldError;

/// Measures three intervals around one exclusive hold of the native store lock.
///
/// The middle interval includes `pause` while the lock is still held.
/// A later call measures a new acquisition. It does not replace this one.
///
/// # Errors
/// Returns an error when the directory is missing, is not mode 0700, or the
/// exclusive flock cannot be taken.
pub(crate) fn measure_lock_hold(root: &Path, pause: Duration) -> Result<Vec<u128>, WorldError> {
    if !super::dir::ensure_private_root(root) {
        return Err(missing());
    }
    let opened = super::open_dir(root).ok_or_else(missing)?;
    let (held, mut intervals) = hold_exclusive(&opened, true, pause).ok_or_else(missing)?;
    let releasing = Instant::now();
    drop(held);
    intervals.push(elapsed(releasing, Instant::now()));
    Ok(intervals)
}

/// Acquires the native store lock and returns it still held.
///
/// The two intervals are acquisition through the in-hold sync, then the
/// rest of the hold through the readiness checks. The caller drops the
/// file to release the flock.
pub(super) fn hold_exclusive(
    dir: &File,
    write: bool,
    pause: Duration,
) -> Option<(File, Vec<u128>)> {
    let before = fstat(dir).ok()?;
    if !super::private_dir(&before) {
        return None;
    }
    if write {
        super::ensure_lock(dir)?;
    }
    let fd = openat(
        dir,
        ".lock",
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let file = File::from(fd);
    if write && fchmod(&file, Mode::from_raw_mode(0o600)).is_err() {
        return None;
    }
    let operation = if write {
        FlockOperation::LockExclusive
    } else {
        FlockOperation::LockShared
    };
    flock(&file, operation).ok()?;
    let acquired = Instant::now();
    if !super::sync_lock_file(&file) {
        return None;
    }
    let synced = Instant::now();
    let silent_until = synced.checked_add(pause).unwrap_or(synced);
    while Instant::now() < silent_until {
        let remaining = silent_until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        thread::sleep(remaining);
    }
    let after = fstat(dir).ok()?;
    let locked = fstat(&file).ok()?;
    let named = statat(dir, ".lock", AtFlags::SYMLINK_NOFOLLOW).ok()?;
    if after.st_dev != before.st_dev
        || after.st_ino != before.st_ino
        || !super::private_dir(&after)
        || locked.st_dev != named.st_dev
        || locked.st_ino != named.st_ino
        || !super::lock_ok(&locked)
        || super::head::generation(&file).is_none()
    {
        return None;
    }
    let checked = Instant::now();
    Some((
        file,
        vec![elapsed(acquired, synced), elapsed(synced, checked)],
    ))
}

fn elapsed(start: Instant, end: Instant) -> u128 {
    end.saturating_duration_since(start).as_nanos()
}

fn missing() -> WorldError {
    WorldError::Qualification("native flock was not held".to_owned())
}

#[cfg(test)]
pub(crate) fn private_hold_dir() -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    let base = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    std::fs::create_dir_all(&base).expect("flock base");
    let base = std::fs::canonicalize(&base).expect("canonical flock base");
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = base.join(format!("native-flock-{nanos}"));
    std::fs::create_dir(&dir).expect("flock dir");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("flock mode");
    dir
}
