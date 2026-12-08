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
    if ledger_contains(dir, &name).is_none() {
        return false;
    }
    match writer_view(dir, lock, kind, case) {
        WriterView::Held => return true,
        WriterView::Missing => {}
        WriterView::Unreadable | WriterView::Replaced => return false,
    }
    let published_marker = if seen != super::MarkerKind::Committed {
        let expected = super::classify(dir, &name);
        if !matches!(
            expected,
            super::MarkerKind::Absent | super::MarkerKind::Pending
        ) {
            return false;
        }
        if !publish_marker(dir, lock, &name, expected) {
            return false;
        }
        true
    } else if !super::sync_directory(dir) {
        return false;
    } else {
        false
    };
    match super::stage::stat_hold(dir, lock, "SIM_WORLD_NATIVE_FAIL_AFTER_MARKER_LOCK_STAT") {
        super::LockHold::Same => {}
        super::LockHold::Replaced => return false,
        super::LockHold::Unreadable => {
            if published_marker {
                super::spoil::hide_new_marker(dir, lock, &name);
            }
            return false;
        }
    }
    #[cfg(test)]
    super::hooks::arm_second_view_sync();
    #[cfg(test)]
    super::hooks::arm_second_marker_read();
    match writer_view(dir, lock, kind, case) {
        WriterView::Held => return true,
        WriterView::Replaced => return false,
        WriterView::Unreadable => {
            if published_marker {
                super::spoil::hide_new_marker(dir, lock, &name);
            }
            return false;
        }
        WriterView::Missing => {}
    }
    #[cfg(test)]
    super::hooks::arm_marker_classify_fail();
    let hold = super::stage::stat_hold(dir, lock, "SIM_WORLD_NATIVE_FAIL_MISSING_VIEW_LOCK_STAT");
    let replaced = matches!(hold, super::LockHold::Replaced);
    if replaced
        || matches!(hold, super::LockHold::Unreadable)
        || !matches!(super::classify(dir, &name), super::MarkerKind::Committed)
    {
        if published_marker && !replaced {
            super::spoil::hide_new_marker(dir, lock, &name);
        }
        return false;
    }
    match add_line(dir, lock, kind, case) {
        LinePublish::Replaced => false,
        LinePublish::Failed => {
            if published_marker {
                super::spoil::hide_new_marker(dir, lock, &name);
            }
            false
        }
        LinePublish::Already => {
            #[cfg(test)]
            super::hooks::arm_already_view_sync();
            let view = writer_view(dir, lock, kind, case);
            if matches!(view, WriterView::Replaced) {
                return false;
            }
            let held = matches!(view, WriterView::Held);
            if published_marker && !held {
                super::spoil::hide_new_marker(dir, lock, &name);
            }
            held
        }
        LinePublish::Standing => true,
    }
}

fn detach_prior_guard(dir: &File) -> bool {
    #[cfg(test)]
    {
        super::hooks::detach_prior_guard(dir)
    }
    #[cfg(not(test))]
    {
        let _ = dir;
        false
    }
}

pub(super) enum Install {
    Ready,
    Changed,
    Rejected,
    Replaced,
}

pub(super) fn finish_install(
    dir: &File,
    lock: &File,
    head: &File,
    seal: &File,
    kind: &str,
    case: &str,
    installed: Option<&str>,
) -> Install {
    match super::stage::held_decision(dir, lock, head, seal, kind, case, installed) {
        super::stage::HeldDecision::Ready => Install::Ready,
        super::stage::HeldDecision::Changed => Install::Changed,
        super::stage::HeldDecision::Rejected => Install::Rejected,
        super::stage::HeldDecision::Replaced => Install::Replaced,
    }
}

enum WriterView {
    Held,
    Missing,
    Unreadable,
    Replaced,
}

fn writer_view(dir: &File, lock: &File, kind: &str, case: &str) -> WriterView {
    let (entries, generation) = match super::stage::primary_observed(dir, lock) {
        super::stage::Observed::Unreadable => return WriterView::Unreadable,
        super::stage::Observed::Open => return block::open_view(dir, lock, kind, case),
        super::stage::Observed::Sealed(entries, generation) => (entries, generation),
    };
    let name = format!("{kind}-{case}");
    let marker = super::classify(dir, &name);
    if matches!(marker, super::MarkerKind::Unreadable) {
        return match super::dir::view_hold(dir, lock) {
            super::LockHold::Replaced => WriterView::Replaced,
            super::LockHold::Same | super::LockHold::Unreadable => WriterView::Unreadable,
        };
    }
    let matched = matches!(marker, super::MarkerKind::Committed)
        && (entries.iter().any(|entry| entry == &name)
            || super::repair::staged_held(dir, lock, kind, case));
    if !matched {
        return WriterView::Missing;
    }
    if block::generation_blocked() {
        return WriterView::Unreadable;
    }
    match super::head::read_generation(lock) {
        super::head::GenerationRead::Unreadable => return WriterView::Unreadable,
        super::head::GenerationRead::Ready(id) if id == generation => {}
        super::head::GenerationRead::Ready(_) | super::head::GenerationRead::Invalid => {
            return WriterView::Missing;
        }
    }
    if block::lock_view_blocked() {
        return WriterView::Unreadable;
    }
    match super::dir::view_hold(dir, lock) {
        super::LockHold::Same => WriterView::Held,
        super::LockHold::Replaced => WriterView::Replaced,
        super::LockHold::Unreadable => WriterView::Unreadable,
    }
}

#[path = "native_store_commit_block.rs"]
mod block;

pub(super) enum LinePublish {
    Failed,
    Already,
    Standing,
    Replaced,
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
        LinePublish::Already | LinePublish::Standing
    )
}

fn publish_marker(dir: &File, lock: &File, name: &str, expected: super::MarkerKind) -> bool {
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
    match super::stage::stat_hold(dir, lock, "SIM_WORLD_NATIVE_FAIL_MARKER_SYNC_LOCK_STAT") {
        super::LockHold::Replaced => {}
        super::LockHold::Same | super::LockHold::Unreadable => {
            super::spoil::drop_marker(dir, name, &file);
        }
    }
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
    let Some(prior) = super::stage::prior(dir, lock) else {
        return LinePublish::Failed;
    };
    let line = format!("{kind}-{case}");
    if prior.laws.iter().any(|entry| entry == &line) {
        return if super::stage::primary_sealed(dir, lock)
            && super::sync_directory(dir)
            && super::lock_bound(dir, lock)
        {
            LinePublish::Already
        } else {
            LinePublish::Failed
        };
    }
    let mut entries = prior.laws;
    entries.push(line);
    entries.sort();
    let Some(bytes) = fresh_bytes(lock, &entries) else {
        return LinePublish::Failed;
    };
    if super::stage::primary_sealed(dir, lock) {
        let Some(saved) = super::stage::stage_beside(dir, &bytes) else {
            return LinePublish::Failed;
        };
        crate::converge::caller_journal::remember(
            kind,
            case,
            &saved,
            &super::head::digest_of(&bytes),
        );
        return LinePublish::Standing;
    }
    if prior.sealed || !super::stage::hold(dir, lock) {
        return LinePublish::Failed;
    }
    let Ok(locked) = fstat(lock) else {
        return LinePublish::Failed;
    };
    if !install(dir, lock, &bytes, &prior.bytes) {
        return LinePublish::Failed;
    }
    detach_after_line(dir);
    if let Some(line) = super::dir::bound_line(dir, lock) {
        return line;
    }
    let Ok(still) = fstat(lock) else {
        return LinePublish::Failed;
    };
    if still.st_dev != locked.st_dev || still.st_ino != locked.st_ino {
        return LinePublish::Failed;
    }
    match super::head::publish_head(dir, lock, &bytes, kind, case) {
        super::head::HeadPut::Durable => super::stage::name_minted(dir, lock, kind, case, &bytes),
        super::head::HeadPut::Absent => restore_prior(dir, lock, &prior.bytes),
        super::head::HeadPut::Rejected => LinePublish::Replaced,
        super::head::HeadPut::Unconfirmed
        | super::head::HeadPut::Changed
        | super::head::HeadPut::Unsynced => LinePublish::Failed,
    }
}

fn fresh_bytes(lock: &File, laws: &[String]) -> Option<Vec<u8>> {
    let id = super::head::fresh_id()?;
    let stat = fstat(lock).ok()?;
    let generation_id = super::head::generation(lock)?;
    super::head::encode(stat.st_dev, stat.st_ino, &generation_id, &id, laws)
}

fn install(dir: &File, lock: &File, bytes: &[u8], prior: &[u8]) -> bool {
    replace_ledger(dir, lock, bytes, prior, true)
}

fn replace_ledger(dir: &File, lock: &File, bytes: &[u8], prior: &[u8], commit_sync: bool) -> bool {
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
        #[cfg(test)]
        super::arm_published_ledger_fail();
        return true;
    }
    let _ = restore_prior(dir, lock, prior);
    false
}

fn restore_prior(dir: &File, lock: &File, prior: &[u8]) -> LinePublish {
    #[cfg(test)]
    super::hooks::arm_lock_stat_off();
    #[cfg(test)]
    super::dir::replace_before_restore(dir);
    if !super::lock_kept(dir, lock) {
        return LinePublish::Replaced;
    }
    #[cfg(test)]
    super::hooks::rewind_prior_guard(dir, prior);
    match prior_seen(dir, prior) {
        PriorSeen::Unreadable => return LinePublish::Failed,
        PriorSeen::Yes => {
            if detach_prior_guard(dir) || !super::lock_kept(dir, lock) {
                return LinePublish::Replaced;
            }
            return super::stage::restore_primary_receipts(dir, lock);
        }
        PriorSeen::No => {}
    }
    if !restore_blocked() && put_prior(dir, prior) {
        let _ = plant_empty_ledger(dir);
    }
    if !super::lock_kept(dir, lock) {
        return LinePublish::Replaced;
    }
    match prior_seen(dir, prior) {
        PriorSeen::Unreadable => return LinePublish::Failed,
        PriorSeen::Yes => return super::stage::restore_primary_receipts(dir, lock),
        PriorSeen::No => {}
    }
    match super::stage::recover(dir, lock) {
        super::stage::Recover::Replaced => return LinePublish::Replaced,
        super::stage::Recover::Open => {}
        _ => return super::dir::line_if_kept(super::lock_kept(dir, lock)),
    }
    let _ = hide_ledger(dir);
    LinePublish::Failed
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
    let Some(mut file) = super::dir::prior_create(dir, &temp) else {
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
    let synced = super::sync_directory(dir);
    if synced {
        #[cfg(test)]
        super::hooks::arm_next_ledger_read_fail();
    }
    synced
}

enum PriorSeen {
    Yes,
    No,
    Unreadable,
}

fn prior_seen(dir: &File, prior: &[u8]) -> PriorSeen {
    match super::read_ledger(dir) {
        None => PriorSeen::Unreadable,
        Some(super::LedgerRead::Absent) => {
            if prior.is_empty() {
                PriorSeen::Yes
            } else {
                PriorSeen::No
            }
        }
        Some(super::LedgerRead::Present(bytes)) => {
            if !prior.is_empty() && bytes == prior {
                PriorSeen::Yes
            } else {
                PriorSeen::No
            }
        }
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
    super::hooks::detach_after_line(dir);
    #[cfg(not(test))]
    {
        let _ = dir;
    }
}

fn ledger_contains(dir: &File, line: &str) -> Option<bool> {
    match super::read_ledger(dir)? {
        super::LedgerRead::Absent => super::stage::receipts_absent(dir).then_some(false),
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
    #[cfg(test)]
    if super::hooks::detach_during_marker_sync(dir) {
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

fn stop_before_rename() {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_EXIT_BEFORE_LEDGER").is_some() {
        std::process::exit(91);
    }
}
