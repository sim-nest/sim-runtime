// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs::File;
use std::io::Write;

use rustix::fs::{
    AtFlags, Mode, OFlags, RenameFlags, fstat, linkat, openat, renameat_with, statat, unlinkat,
};
use rustix::io::Errno;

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
                if !retract_line(dir, lock, kind, case) {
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
    if !super::lock_bound(dir, lock) {
        return false;
    }
    if super::synced_commit(dir, lock, kind, case) {
        return true;
    }
    if !super::lock_bound(dir, lock)
        || !matches!(super::classify(dir, &name), super::MarkerKind::Committed)
    {
        return false;
    }
    match add_line(dir, lock, kind, case) {
        LinePublish::Failed => false,
        LinePublish::Already => super::synced_commit(dir, lock, kind, case),
        LinePublish::Standing => true,
        LinePublish::Installed => {
            if super::synced_commit(dir, lock, kind, case) {
                true
            } else {
                clear_fresh_line(dir, lock, kind, case);
                false
            }
        }
    }
}

enum LinePublish {
    Failed,
    Already,
    Installed,
    Standing,
}

#[cfg(test)]
pub(super) fn publish_ledger_line(dir: &File, kind: &str, case: &str) -> bool {
    let Ok(fd) = openat(
        dir,
        ".lock",
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let lock = File::from(fd);
    matches!(
        add_line(dir, &lock, kind, case),
        LinePublish::Already | LinePublish::Installed | LinePublish::Standing
    )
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
    let Ok(again) = fstat(&pending) else {
        let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
        return false;
    };
    if again.st_nlink != 1 || again.st_ino != want.st_ino || again.st_dev != want.st_dev {
        let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
        return false;
    }
    chmod_pending_for_test(&pending);
    if !super::pending_fd(&pending) {
        let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
        return false;
    }
    let Ok(new_fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
        return false;
    };
    let new_marker = File::from(new_fd);
    let Ok(new_stat) = fstat(&new_marker) else {
        let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
        return false;
    };
    if new_stat.st_ino == want.st_ino && new_stat.st_dev == want.st_dev {
        let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
        return false;
    }
    // A test may add another link after this check. Unlink then removes only
    // the temporary name, so a reverse exchange would target a missing path.
    extra_pending_link(dir, temp);
    if unlinkat(dir, temp, AtFlags::empty()).is_err() {
        let _ = renameat_with(dir, temp, dir, name, RenameFlags::EXCHANGE);
        return false;
    }
    match fstat(&pending) {
        Ok(stat) if stat.st_nlink == 0 && stat.st_ino == want.st_ino => true,
        _ => {
            undo_new_marker(dir, name, &pending, &new_marker);
            false
        }
    }
}

fn undo_new_marker(dir: &File, name: &str, pending: &File, new_marker: &File) {
    let hold = super::temp_name();
    if renameat_with(dir, name, dir, hold.as_str(), RenameFlags::NOREPLACE).is_ok() {
        let _ = linkat(pending, "", dir, name, AtFlags::EMPTY_PATH);
        let _ = super::unlink_if_same(dir, &hold, new_marker);
    }
    let _ = super::unlink_if_same(dir, name, new_marker);
}

fn chmod_pending_for_test(pending: &File) {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_CHMOD_PENDING").is_some() {
        let _ = rustix::fs::fchmod(pending, Mode::from_raw_mode(0o644));
    }
    #[cfg(not(test))]
    {
        let _ = pending;
    }
}

fn extra_pending_link(dir: &File, temp: &str) {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_EXTRA_LINK").is_some() {
        let extra = super::temp_name();
        let _ = linkat(dir, temp, dir, extra.as_str(), AtFlags::empty());
    }
    #[cfg(not(test))]
    {
        let _ = (dir, temp);
    }
}

fn add_line(dir: &File, lock: &File, kind: &str, case: &str) -> LinePublish {
    let Some(body) = super::read_ledger(dir) else {
        return LinePublish::Failed;
    };
    let (prior, prior_laws) = match body {
        super::LedgerRead::Absent => (Vec::new(), Vec::new()),
        super::LedgerRead::Present(bytes) => {
            let Some(parsed) = super::head::parse(&bytes) else {
                return LinePublish::Failed;
            };
            let committed = if super::head::matches_lock(lock, parsed.dev, parsed.ino)
                && super::head::head_matches(dir, &bytes)
            {
                parsed.laws
            } else {
                Vec::new()
            };
            (bytes, committed)
        }
    };
    let line = format!("{kind}-{case}");
    if prior_laws.iter().any(|entry| entry == &line) {
        return if super::head::head_matches(dir, &prior) && super::sync_directory(dir) {
            LinePublish::Already
        } else {
            LinePublish::Failed
        };
    }
    let mut entries = prior_laws;
    entries.push(line);
    entries.sort();
    let Some(bytes) = fresh_bytes(lock, &entries) else {
        return LinePublish::Failed;
    };
    let Ok(locked) = fstat(lock) else {
        return LinePublish::Failed;
    };
    if !install(dir, &bytes, &prior) {
        return LinePublish::Failed;
    }
    detach_after_line(dir);
    if !super::lock_bound(dir, lock) {
        return LinePublish::Installed;
    }
    let Ok(still) = fstat(lock) else {
        return LinePublish::Installed;
    };
    if still.st_dev != locked.st_dev || still.st_ino != locked.st_ino {
        return LinePublish::Installed;
    }
    match super::head::publish_head(dir, lock, &bytes) {
        super::head::HeadPut::Durable | super::head::HeadPut::Unconfirmed => LinePublish::Standing,
        super::head::HeadPut::Absent | super::head::HeadPut::Rejected => LinePublish::Installed,
    }
}

fn fresh_bytes(lock: &File, laws: &[String]) -> Option<Vec<u8>> {
    let id = super::head::fresh_id()?;
    let stat = fstat(lock).ok()?;
    super::head::encode(stat.st_dev, stat.st_ino, &id, laws)
}

fn retract_line(dir: &File, lock: &File, kind: &str, case: &str) -> bool {
    let Some(super::LedgerRead::Present(prior)) = super::read_ledger(dir) else {
        return false;
    };
    let Some(parsed) = super::head::parse(&prior) else {
        return false;
    };
    let line = format!("{kind}-{case}");
    let mut laws = parsed.laws;
    let before = laws.len();
    laws.retain(|entry| entry != &line);
    if laws.len() == before {
        return true;
    }
    let Some(bytes) = fresh_bytes(lock, &laws) else {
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
    if !restore_blocked()
        && put_prior(dir, prior)
        && !plant_empty_ledger(dir)
        && prior_visible(dir, prior)
    {
        return;
    }
    let _ = hide_ledger(dir);
}

fn plant_empty_ledger(dir: &File) -> bool {
    #[cfg(test)]
    {
        if std::env::var_os("SIM_WORLD_NATIVE_PLANT_EMPTY").is_none() {
            return false;
        }
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        let Some(mut mark) = super::exclusive_create(dir, ".planted") else {
            return false;
        };
        if mark.write_all(b"planted\n").is_err() {
            return false;
        }
        super::exclusive_create(dir, LEDGER).is_some()
    }
    #[cfg(not(test))]
    {
        let _ = dir;
        false
    }
}

fn restore_blocked() -> bool {
    #[cfg(test)]
    {
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_RESTORE").is_some()
    }
    #[cfg(not(test))]
    {
        false
    }
}

fn put_prior(dir: &File, prior: &[u8]) -> bool {
    // An empty slice is an absent name. A present empty file never reaches restore.
    if prior.is_empty() {
        return remove_ledger(dir) && super::sync_directory(dir);
    }
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return false;
    };
    if file.write_all(prior).is_err() || !super::sync_file(&file) || !super::sync_directory(dir) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if renameat_with(dir, temp.as_str(), dir, LEDGER, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    super::sync_directory(dir)
}

fn prior_visible(dir: &File, prior: &[u8]) -> bool {
    match super::read_ledger(dir) {
        Some(super::LedgerRead::Absent) => prior.is_empty(),
        Some(super::LedgerRead::Present(bytes)) => !prior.is_empty() && bytes == prior,
        None => false,
    }
}

fn hide_ledger(dir: &File) -> bool {
    if hide_blocked() {
        return false;
    }
    let hold = super::temp_name();
    if renameat_with(dir, LEDGER, dir, hold.as_str(), RenameFlags::NOREPLACE).is_err()
        && !(remove_ledger(dir) && super::sync_directory(dir))
    {
        return false;
    }
    if !super::sync_directory(dir) {
        return false;
    }
    matches!(
        statat(dir, LEDGER, AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    )
}

fn hide_blocked() -> bool {
    #[cfg(test)]
    {
        std::env::var_os("SIM_WORLD_NATIVE_FAIL_HIDE").is_some()
    }
    #[cfg(not(test))]
    {
        false
    }
}

fn clear_fresh_line(dir: &File, lock: &File, kind: &str, case: &str) {
    let line = format!("{kind}-{case}");
    match ledger_contains(dir, &line) {
        Some(true) => {
            let _ = retract_line(dir, lock, kind, case);
            if !matches!(ledger_contains(dir, &line), Some(false)) {
                let _ = hide_ledger(dir);
            }
        }
        Some(false) => {}
        None => {
            let _ = hide_ledger(dir);
        }
    }
}

fn remove_ledger(dir: &File) -> bool {
    let file = match openat(
        dir,
        LEDGER,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => File::from(fd),
        Err(Errno::NOENT) => return true,
        Err(_) => return false,
    };
    if fstat(&file).is_err() {
        return false;
    }
    if !super::unlink_if_same(dir, LEDGER, &file) {
        return false;
    }
    matches!(
        statat(dir, LEDGER, AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    )
}

fn detach_after_line(dir: &File) {
    #[cfg(test)]
    {
        if std::env::var_os("SIM_WORLD_NATIVE_DETACH_AFTER_LINE").is_none() {
            return;
        }
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let replacement = super::temp_name();
        if super::exclusive_create(dir, &replacement).is_none() {
            return;
        }
        let _ = renameat_with(
            dir,
            replacement.as_str(),
            dir,
            ".lock",
            RenameFlags::empty(),
        );
    }
    #[cfg(not(test))]
    {
        let _ = dir;
    }
}

fn ledger_contains(dir: &File, line: &str) -> Option<bool> {
    match super::read_ledger(dir)? {
        super::LedgerRead::Absent => Some(false),
        super::LedgerRead::Present(bytes) => {
            let entries = super::parse_ledger(&bytes)?;
            Some(entries.iter().any(|entry| entry == line))
        }
    }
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
