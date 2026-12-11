// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One attempt is one journal head and one repair id.
//!
//! Two names that both read the same `open N` are that attempt, even
//! when the inode numbers differ. The public name becomes the inode the
//! hold already names before the hold is unlinked. A failed unlink then
//! leaves one inode. An image that already has two open bodies is
//! collapsed by the receipt owner, not by renaming a foreign hold.

use std::fs::File;
use std::io::Read;

use rustix::fs::{
    AtFlags, Mode, OFlags, RenameFlags, fstat, linkat, openat, renameat_with, statat,
};

use super::super::StoreOutcome::{self, Failed, Settled, Unsettled};

pub(crate) fn split_open(dir: &File, kind: &str, case: &str) -> bool {
    let name = super::super::record_name(kind, case);
    let hold = super::hold_name(&name);
    if same_inode(dir, &name, &hold) {
        return false;
    }
    match (open_text(dir, &name), open_text(dir, &hold)) {
        (Some(public), Some(saved)) => public == saved,
        _ => false,
    }
}

pub(crate) fn unlink_hold(dir: &File, hold: &str) -> bool {
    #[cfg(test)]
    if fail_hold_unlink_once() {
        return false;
    }
    super::unlink_name(dir, hold)
}

pub(super) fn release_held_open(
    dir: &File,
    name: &str,
    hold: &str,
    kept: &mut File,
    pending: &str,
    selected: &dyn Fn() -> bool,
) -> StoreOutcome {
    let super::super::Record::Open(id) = super::super::parse_record(pending.as_bytes()) else {
        return Failed;
    };
    if !super::super::same_name(dir, name, kept) {
        return Failed;
    }
    // The hold already names this inode. Rewrite `open N` here, then
    // drop the extra name. A failed unlink leaves that one inode.
    if same_inode(dir, name, hold) {
        if !super::rewrite_pending(kept, pending) {
            return Failed;
        }
        return finish_unheld(dir, name, hold, kept, id, selected);
    }
    // A different inode becomes the public name only when it is this
    // attempt. Write `open N` onto the hold inode first when it still
    // reads this attempt's `done`, then point the public name at it.
    // A foreign body is not renamed and not finished.
    if prepare_hold_open(dir, hold, id, pending)
        && rebind_public_to_held_open(dir, name, hold, pending)
    {
        let Some(public) = super::open_kept(dir, name) else {
            return Unsettled;
        };
        return finish_unheld(dir, name, hold, &public, id, selected);
    }
    // This fault skips the rebind and rewrites the public inode. A failed
    // unlink then leaves two open bodies for the next healthy writer.
    // A failed rebind in production does not create that pair.
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_PUBLIC_REBIND").is_some()
        && hold_reads(dir, hold, pending)
    {
        if !super::rewrite_pending(kept, pending) {
            return Failed;
        }
        return finish_unheld(dir, name, hold, kept, id, selected);
    }
    Unsettled
}

fn finish_unheld(
    dir: &File,
    name: &str,
    hold: &str,
    record: &File,
    id: u64,
    selected: &dyn Fn() -> bool,
) -> StoreOutcome {
    #[cfg(test)]
    let path_fd = super::super::receipt::test_directory(dir, "SIM_WORLD_NATIVE_RELEASE_PATH_FD");
    #[cfg(test)]
    let release = path_fd.as_ref().unwrap_or(dir);
    #[cfg(not(test))]
    let release = dir;
    if !unlink_hold(release, hold) || !super::super::super::sync_directory(release) {
        return Unsettled;
    }
    if super::super::receipt::finish_record(dir, name, record, id, selected) {
        Settled
    } else {
        Unsettled
    }
}

fn rebind_public_to_held_open(dir: &File, name: &str, hold: &str, pending: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_PUBLIC_REBIND").is_some() {
        return false;
    }
    if !hold_reads(dir, hold, pending) {
        return false;
    }
    if same_inode(dir, name, hold) {
        return sync_name(dir, hold);
    }
    let temp = super::super::super::temp_name();
    if linkat(dir, hold, dir, temp.as_str(), AtFlags::empty()).is_err() {
        return false;
    }
    if renameat_with(dir, temp.as_str(), dir, name, RenameFlags::empty()).is_err() {
        let _ = super::unlink_name(dir, &temp);
        return false;
    }
    true
}

fn prepare_hold_open(dir: &File, hold: &str, id: u64, pending: &str) -> bool {
    if hold_reads(dir, hold, pending) {
        return true;
    }
    hold_done(dir, hold).is_some_and(|text| text == format!("done {id}\n"))
        && rewrite_named(dir, hold, pending)
}

fn rewrite_named(dir: &File, name: &str, bytes: &str) -> bool {
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    super::rewrite_pending(&mut File::from(fd), bytes)
}

fn hold_reads(dir: &File, hold: &str, pending: &str) -> bool {
    open_text(dir, hold).is_some_and(|text| text == pending) && sync_name(dir, hold)
}

fn hold_done(dir: &File, hold: &str) -> Option<String> {
    body_text(dir, hold, "done ")
}

fn sync_name(dir: &File, name: &str) -> bool {
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    super::super::super::sync_file(&File::from(fd))
}

fn same_inode(dir: &File, left: &str, right: &str) -> bool {
    let Ok(named) = statat(dir, left, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    let Ok(saved) = statat(dir, right, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    named.st_dev == saved.st_dev && named.st_ino == saved.st_ino
}

fn open_text(dir: &File, name: &str) -> Option<String> {
    body_text(dir, name, "open ")
}

fn body_text(dir: &File, name: &str, prefix: &str) -> Option<String> {
    let fd = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let mut file = File::from(fd);
    let mode = super::hold_mode(&file).ok()?;
    let stat = fstat(&file).ok()?;
    if !rustix::fs::FileType::from_raw_mode(mode).is_file()
        || mode & 0o444 == 0
        || stat.st_size <= 0
        || stat.st_size > 32
    {
        return None;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    if file.read(&mut bytes).ok()? != bytes.len() {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    let rest = text.strip_prefix(prefix)?.strip_suffix('\n')?;
    let id = rest.parse::<u64>().ok()?;
    if id < 1 || rest != id.to_string() {
        return None;
    }
    Some(text)
}

#[cfg(test)]
fn fail_hold_unlink_once() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_UNLINK").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}
