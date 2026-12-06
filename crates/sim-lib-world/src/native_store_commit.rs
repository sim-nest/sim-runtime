// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs::File;
use std::io::Write;

use rustix::fs::{
    AtFlags, Mode, OFlags, RenameFlags, fstat, openat, renameat_with, statat, unlinkat,
};

const LEDGER: &str = "ledger";

pub(super) fn commit_case(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    seen: super::MarkerKind,
) -> bool {
    let name = format!("{kind}-{case}");
    if seen != super::MarkerKind::Committed {
        match ledger_contains(dir, &name) {
            None => return false,
            Some(true) => {
                if !retract_line(dir, kind, case) {
                    return false;
                }
            }
            Some(false) => {}
        }
        let expected = super::classify(dir, &name);
        if !matches!(
            expected,
            super::MarkerKind::Absent | super::MarkerKind::Pending
        ) {
            return super::synced_commit(dir, lock, kind, case);
        }
        if !publish_marker(dir, &name, expected) {
            return false;
        }
    } else if !super::sync_directory(dir) {
        return false;
    }
    if super::synced_commit(dir, lock, kind, case) {
        return true;
    }
    add_line(dir, kind, case) && super::synced_commit(dir, lock, kind, case)
}

#[cfg(test)]
pub(super) fn publish_ledger_line(dir: &File, kind: &str, case: &str) -> bool {
    add_line(dir, kind, case)
}

fn publish_marker(dir: &File, name: &str, expected: super::MarkerKind) -> bool {
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return false;
    };
    if file.write_all(super::MARKER).is_err() || !super::sync_marker(&file) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    let published = if expected == super::MarkerKind::Pending {
        exchange_pending(dir, name, &temp)
    } else {
        renameat_with(dir, temp.as_str(), dir, name, RenameFlags::NOREPLACE).is_ok()
    };
    if !published {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if sync_marker_directory(dir) {
        return true;
    }
    let _ = super::unlink_if_same(dir, name, &file);
    let _ = super::sync_directory(dir);
    false
}

fn exchange_pending(dir: &File, name: &str, temp: &str) -> bool {
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let pending = File::from(fd);
    if !super::pending_fd(&pending) {
        return false;
    }
    let Ok(want) = fstat(&pending) else {
        return false;
    };
    if renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE).is_err() {
        return false;
    }
    let swapped = statat(dir, temp, AtFlags::SYMLINK_NOFOLLOW).ok();
    let still = fstat(&pending).ok();
    let matched = match (swapped, still) {
        (Some(named), Some(opened)) => {
            named.st_dev == opened.st_dev
                && named.st_ino == opened.st_ino
                && opened.st_dev == want.st_dev
                && opened.st_ino == want.st_ino
        }
        _ => false,
    };
    if !matched {
        let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
        return false;
    }
    let removed = unlinkat(dir, temp, AtFlags::empty()).is_ok();
    let gone = fstat(&pending).ok().is_some_and(|stat| stat.st_nlink == 0);
    if removed && gone {
        return true;
    }
    let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
    false
}

fn add_line(dir: &File, kind: &str, case: &str) -> bool {
    let Some(prior) = current_bytes(dir) else {
        return false;
    };
    let Some(mut entries) = super::parse_ledger(&prior) else {
        return false;
    };
    let line = format!("{kind}-{case}");
    if entries.iter().any(|entry| entry == &line) {
        return super::sync_directory(dir);
    }
    entries.push(line);
    entries.sort();
    let Some(bytes) = encode(&entries) else {
        return false;
    };
    install(dir, &bytes, &prior)
}

fn retract_line(dir: &File, kind: &str, case: &str) -> bool {
    let Some(prior) = current_bytes(dir) else {
        return false;
    };
    let Some(mut entries) = super::parse_ledger(&prior) else {
        return false;
    };
    let line = format!("{kind}-{case}");
    let before = entries.len();
    entries.retain(|entry| entry != &line);
    if entries.len() == before {
        return true;
    }
    let Some(bytes) = encode(&entries) else {
        return false;
    };
    replace_ledger(dir, &bytes, &prior, false)
}

fn install(dir: &File, bytes: &[u8], prior: &[u8]) -> bool {
    replace_ledger(dir, bytes, prior, true)
}

fn replace_ledger(dir: &File, bytes: &[u8], prior: &[u8], commit_sync: bool) -> bool {
    if bytes.is_empty() {
        return remove_ledger(dir) && super::sync_directory(dir);
    }
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return false;
    };
    if file.write_all(bytes).is_err() || !super::sync_file(&file) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if !super::sync_directory(dir) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if commit_sync {
        stop_before_rename();
    }
    if renameat_with(dir, temp.as_str(), dir, LEDGER, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    let synced = if commit_sync {
        sync_ledger_published(dir)
    } else {
        super::sync_directory(dir)
    };
    if synced {
        return true;
    }
    restore_prior(dir, prior);
    false
}

fn restore_prior(dir: &File, prior: &[u8]) {
    if prior.is_empty() {
        let _ = remove_ledger(dir);
        let _ = super::sync_directory(dir);
        return;
    }
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return;
    };
    if file.write_all(prior).is_err() || !super::sync_file(&file) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return;
    }
    if renameat_with(dir, temp.as_str(), dir, LEDGER, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return;
    }
    let _ = super::sync_directory(dir);
}

fn remove_ledger(dir: &File) -> bool {
    let Ok(fd) = openat(
        dir,
        LEDGER,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return true;
    };
    let file = File::from(fd);
    super::unlink_if_same(dir, LEDGER, &file)
}

fn current_bytes(dir: &File) -> Option<Vec<u8>> {
    let fd = match openat(
        dir,
        LEDGER,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Some(Vec::new()),
        Err(_) => return None,
    };
    let file = File::from(fd);
    if !super::sync_file(&file) {
        return None;
    }
    super::lock_bytes(&file)
}

fn ledger_contains(dir: &File, line: &str) -> Option<bool> {
    let bytes = current_bytes(dir)?;
    let entries = super::parse_ledger(&bytes)?;
    Some(entries.iter().any(|entry| entry == line))
}

fn encode(entries: &[String]) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    for entry in entries {
        bytes.extend(entry.as_bytes());
        bytes.push(b'\n');
    }
    (bytes.len() <= super::LEDGER_LIMIT as usize).then_some(bytes)
}

fn sync_marker_directory(dir: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_MARKER_DIR_SYNC").is_some() {
        return false;
    }
    super::sync_directory(dir)
}

fn sync_ledger_published(dir: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_LEDGER_DIR_SYNC").is_some() {
        return false;
    }
    super::sync_directory(dir)
}

#[cfg(test)]
fn stop_before_rename() {
    if std::env::var_os("SIM_WORLD_NATIVE_EXIT_BEFORE_LEDGER").is_some() {
        std::process::exit(91);
    }
}

#[cfg(not(test))]
fn stop_before_rename() {}
