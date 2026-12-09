// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Attempt-bound hold for one repair acknowledgement.
//!
//! The hold is a stable name, not a random link. Fresh zero work accepts
//! `done` only while that name is absent. A same-inode hold is the pending
//! journal recovery of a genuine done record. A different inode is the
//! original body saved before a done rename. Failed cleanup leaves the
//! hold, so a visible `done` alone does not promote the attempt. A hold
//! that still names an id occupies that id. The next attempt takes the
//! following one, so a later restore cannot put the older body back.
//! Only a missing hold is unoccupied. A failed read refuses the next id.
//! An absent public name does not free a held id. A failed mode check
//! is not a readable record. The hold stays until the directory is
//! durable. A mode of zero on the hold is not an id.
//! A successful unlink completes that release. A hard-link
//! refusal is the filesystem error. A rename that lands is
//! not erased, and a failed body sync restores the done.
//! That restored done is not rewritten in the same release.
//! A failed lookup does not clear the only body. A probe
//! name is not reused. EEXIST tries another name, and a
//! later refusal is still a refusal. Kept is a read-back of
//! done. An open write that fails before any byte lands is
//! not kept, so a same-inode release can drop that public
//! name. One failed rollback is retried. A restored done
//! ends the release, including a pathname fallback. Running
//! out of probe names is not success and not a refusal.
//! That unresolved probe keeps the done and the hold.
//! A rename that leaves the public name is unlinked.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{
    AtFlags, Mode, OFlags, RenameFlags, fchmod, fstat, linkat, openat, renameat_with, statat,
    unlinkat,
};
use rustix::io::Errno;

#[path = "native_store_repair_hold_probe.rs"]
mod probe;

#[cfg(test)]
#[path = "native_store_repair_hold_hooks.rs"]
mod hooks;

enum Hold {
    Absent,
    Same,
    Different,
    Unreadable,
}

pub(super) fn pending(dir: &File, kind: &str, case: &str) -> bool {
    !matches!(relation(dir, &super::record_name(kind, case)), Hold::Absent)
}

pub(super) fn foreign_hold(dir: &File, kind: &str, case: &str) -> bool {
    matches!(
        relation(dir, &super::record_name(kind, case)),
        Hold::Different | Hold::Unreadable
    )
}

pub(super) fn hold_absent(dir: &File, kind: &str, case: &str) -> bool {
    let hold = hold_name(&super::record_name(kind, case));
    matches!(
        statat(dir, hold.as_str(), AtFlags::SYMLINK_NOFOLLOW),
        Err(Errno::NOENT)
    )
}

pub(super) fn pin_same(dir: &File, kind: &str, case: &str) -> bool {
    let name = super::record_name(kind, case);
    match relation(dir, &name) {
        Hold::Absent => link_hold(dir, &name),
        Hold::Same => super::super::sync_directory(dir),
        Hold::Different | Hold::Unreadable => false,
    }
}

pub(super) fn finish_done(dir: &File, kind: &str, case: &str) -> bool {
    let name = super::record_name(kind, case);
    match relation(dir, &name) {
        Hold::Absent => true,
        Hold::Same => release(dir, &name),
        Hold::Different => {
            // A hold for another id is not this attempt. Restoring it
            // would leave that older done unheld, and a cold reader
            // would treat the failed retry as zero work.
            if same_attempt(dir, &name) {
                let _ = restore(dir, &name);
            }
            false
        }
        Hold::Unreadable => false,
    }
}

pub(super) fn pin_before_done(dir: &File, name: &str) -> bool {
    #[cfg(test)]
    if hooks::fail_pin_before_done() {
        return false;
    }
    match relation(dir, name) {
        Hold::Absent => link_hold(dir, name),
        Hold::Same => super::super::sync_directory(dir),
        Hold::Different => same_attempt(dir, name),
        Hold::Unreadable => false,
    }
}

pub(super) fn after_done(dir: &File, name: &str, published: bool) -> bool {
    #[cfg(test)]
    super::law::pause_done(!published);
    if published {
        return release(dir, name);
    }
    if matches!(relation(dir, name), Hold::Different) {
        let _ = restore(dir, name);
    }
    false
}

fn link_hold(dir: &File, name: &str) -> bool {
    let hold = hold_name(name);
    linkat(dir, name, dir, hold.as_str(), AtFlags::empty()).is_ok()
        && super::super::sync_directory(dir)
}

fn release(dir: &File, name: &str) -> bool {
    // Read the original done id before any later rewrite. The hold
    // stays until the directory is durable. Unlinking first leaves a
    // readable done with no hold when every later repair fails, and a
    // cold reader then reports zero work.
    let Some(mut kept) = open_kept(dir, name) else {
        return false;
    };
    let Some(next) = captured_open(&mut kept) else {
        return false;
    };
    let hold = hold_name(name);
    if directory_durable(dir) {
        return drop_confirmed(dir, &hold);
    }
    // The directory is not durable and the hold is still linked.
    // A refusal is the link error itself. Only that refusal may
    // rewrite the record before the hold name disappears. A link,
    // another link error, or an unresolved probe keeps the done
    // and the hold.
    if !matches!(hard_link_works(dir, name), LinkProbe::Refused) {
        return false;
    }
    // Kept is a read-back of done. That saved body ends the release
    // before a later rewrite or clear can drop it.
    if ends_release(write_open(&mut kept, &next), dir, &hold)
        || ends_release(path_reopen(dir, name), dir, &hold)
    {
        return false;
    }
    if rename_onto_hold(dir, name, &hold) {
        return false;
    }
    // Clearing is allowed only when a successful lookup proves the
    // hold is a different inode. A stat error is not that proof.
    if !matches!(bodies(dir, name, &hold), Bodies::Different) {
        return false;
    }
    if clear_kept(&mut kept) || hide_kept(&kept) {
        return false;
    }
    false
}

fn directory_durable(dir: &File) -> bool {
    #[cfg(test)]
    if hooks::fail_hold_release() {
        return false;
    }
    super::super::sync_directory(dir)
}

fn drop_confirmed(dir: &File, hold: &str) -> bool {
    if !unlink_name(dir, hold) {
        return false;
    }
    // Unlink under the lock completed the release. A later lookup
    // can fail without putting the name back, so that miss must not
    // make the writer unretained while a cold reader sees the done.
    let _ = absent_after_unlink(dir, hold);
    let _ = super::super::sync_directory(dir);
    true
}

fn absent_after_unlink(dir: &File, hold: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_GONE").is_some() {
        return false;
    }
    super::super::name_absent(dir, hold)
}

fn unlink_name(dir: &File, name: &str) -> bool {
    match unlinkat(dir, name, AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => true,
        Err(_) => false,
    }
}

enum LinkProbe {
    Linked,
    Refused,
    Unresolved,
}

fn hard_link_works(dir: &File, name: &str) -> LinkProbe {
    // EEXIST tries a fresh name. A missing mark, or exhausting
    // the names, is not a link and not a refusal, so the hold stays.
    #[cfg(test)]
    hooks::plant_pid_probes(dir, name);
    #[cfg(test)]
    hooks::plant_repeated_mark(dir, name);
    for _ in 0..32 {
        let Some(probe) = probe::fresh_probe_name(name) else {
            return LinkProbe::Unresolved;
        };
        match probe_link(dir, name, &probe) {
            Ok(()) => {
                let _ = unlink_probe(dir, &probe);
                return LinkProbe::Linked;
            }
            Err(Errno::EXIST) => {}
            Err(Errno::OPNOTSUPP)
            | Err(Errno::NOSYS)
            | Err(Errno::PERM)
            | Err(Errno::XDEV)
            | Err(Errno::MLINK) => return LinkProbe::Refused,
            Err(_) => return LinkProbe::Linked,
        }
    }
    LinkProbe::Unresolved
}

fn unlink_probe(dir: &File, probe: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_UNLINK").is_some() {
        return false;
    }
    unlinkat(dir, probe, AtFlags::empty()).is_ok() || super::super::name_absent(dir, probe)
}

fn probe_link(dir: &File, from: &str, to: &str) -> Result<(), Errno> {
    #[cfg(test)]
    if hooks::probe_exist_four() {
        return Err(Errno::EXIST);
    }
    #[cfg(test)]
    if hooks::probe_exist_once() {
        return Err(Errno::EXIST);
    }
    #[cfg(test)]
    if hooks::probe_exist_exhausted() {
        return Err(Errno::EXIST);
    }
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_RELINK").is_some() {
        return Err(Errno::OPNOTSUPP);
    }
    linkat(dir, from, dir, to, AtFlags::empty())
}

fn rename_onto_hold(dir: &File, name: &str, hold: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_RENAME").is_some() {
        return false;
    }
    // Two names for one done do not move. Drop the public name and
    // keep the hold, which already has the body.
    if same_file(dir, name, hold) {
        if !unlink_name(dir, name) {
            return false;
        }
        let _ = super::super::sync_directory(dir);
        return true;
    }
    if renameat_with(dir, name, dir, hold, RenameFlags::empty()).is_err() {
        return false;
    }
    // A same inode renames without removing the public name. Drop
    // that name. A failed directory sync is not a failed rename.
    if !super::super::name_absent(dir, name) && !unlink_name(dir, name) {
        return false;
    }
    let _ = sync_after_rename(dir);
    true
}

fn sync_after_rename(dir: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_RENAME_SYNC").is_some() {
        return false;
    }
    super::super::sync_directory(dir)
}

enum Bodies {
    Same,
    Different,
    Unknown,
}

fn body_stat(dir: &File, name: &str) -> Result<rustix::fs::Stat, Errno> {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_BODY_STAT").is_some() {
        return Err(Errno::IO);
    }
    statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)
}

fn bodies(dir: &File, name: &str, hold: &str) -> Bodies {
    let Ok(named) = body_stat(dir, name) else {
        return Bodies::Unknown;
    };
    let Ok(saved) = body_stat(dir, hold) else {
        return Bodies::Unknown;
    };
    if saved.st_dev == named.st_dev && saved.st_ino == named.st_ino {
        Bodies::Same
    } else {
        Bodies::Different
    }
}

fn same_file(dir: &File, name: &str, hold: &str) -> bool {
    // A failed lookup is not proof that the inodes differ.
    matches!(bodies(dir, name, hold), Bodies::Same)
}

fn clear_kept(file: &mut File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_TRUNCATE").is_some() {
        return false;
    }
    file.set_len(0).is_ok() && super::super::sync_file(file)
}

fn hide_kept(file: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_MODE").is_some() {
        return false;
    }
    fchmod(file, Mode::from_raw_mode(0)).is_ok()
}

fn captured_open(file: &mut File) -> Option<String> {
    let Ok(stat) = fstat(&*file) else {
        return None;
    };
    if stat.st_size <= 0 || stat.st_size > 32 {
        return None;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    if file.read(&mut bytes).ok() != Some(bytes.len()) {
        return None;
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return None;
    };
    let rest = text.strip_prefix("done ")?;
    Some(format!("open {rest}"))
}

enum OpenWrite {
    Complete,
    None,
    Partial,
}

fn replace_bytes(file: &mut File, bytes: &str) -> OpenWrite {
    #[cfg(test)]
    if hooks::refuse_replace(bytes) {
        return OpenWrite::None;
    }
    if file.seek(SeekFrom::Start(0)).is_err() {
        return OpenWrite::None;
    }
    let data = bytes.as_bytes();
    let mut landed = 0usize;
    while landed < data.len() {
        #[cfg(test)]
        if hooks::open_write_zero_once(bytes) {
            break;
        }
        match file.write(&data[landed..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => landed += n,
        }
    }
    if landed == 0 {
        OpenWrite::None
    } else if landed == data.len() && file.set_len(data.len() as u64).is_ok() {
        OpenWrite::Complete
    } else {
        OpenWrite::Partial
    }
}

enum OpenBody {
    Open,
    Kept,
    Untouched,
    Blocked,
}

fn ends_release(body: OpenBody, dir: &File, hold: &str) -> bool {
    match body {
        OpenBody::Untouched => false,
        OpenBody::Open => {
            let _ = unlink_name(dir, hold);
            true
        }
        OpenBody::Kept | OpenBody::Blocked => true,
    }
}

fn commit_replacement(file: &mut File, next: &str, done: &str) -> OpenBody {
    // No open byte landed. That is not a restored body, even when
    // the following read fails. Release continues and can drop the
    // public name. A partial body is restored instead.
    match replace_bytes(file, next) {
        OpenWrite::None => OpenBody::Untouched,
        OpenWrite::Partial => restore_done(file, done),
        OpenWrite::Complete => {
            if replacement_synced(file) {
                OpenBody::Open
            } else {
                restore_done(file, done)
            }
        }
    }
}

fn restore_done(file: &mut File, done: &str) -> OpenBody {
    if !matches!(replace_bytes(file, done), OpenWrite::Complete) {
        let _ = replace_bytes(file, done);
    }
    let _ = super::super::sync_file(file);
    if reads_as(file, done) {
        OpenBody::Kept
    } else {
        OpenBody::Blocked
    }
}

fn reads_as(file: &mut File, text: &str) -> bool {
    read_small(file).is_some_and(|found| found == text)
}

fn replacement_synced(file: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE_SYNC").is_some()
        || hooks::fail_write_sync_once()
    {
        return false;
    }
    super::super::sync_file(file)
}

fn write_open(file: &mut File, next: &str) -> OpenBody {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE").is_some() {
        return OpenBody::Untouched;
    }
    let Some(rest) = next.strip_prefix("open ") else {
        return OpenBody::Untouched;
    };
    commit_replacement(file, next, &format!("done {rest}"))
}

fn open_kept(dir: &File, name: &str) -> Option<File> {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_KEPT_OPEN").is_some() {
        return None;
    }
    let fd = openat(
        dir,
        name,
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    Some(File::from(fd))
}

fn rewrite_kept(file: &mut File) -> OpenBody {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_KEPT_READ").is_some() {
        return OpenBody::Untouched;
    }
    let Some(original) = read_small(file) else {
        return OpenBody::Untouched;
    };
    let Some(rest) = original.strip_prefix("done ") else {
        return OpenBody::Untouched;
    };
    commit_replacement(file, &format!("open {rest}"), &original)
}

fn read_small(file: &mut File) -> Option<String> {
    #[cfg(test)]
    if hooks::fail_read_once() {
        return None;
    }
    let stat = fstat(&*file).ok()?;
    if stat.st_size <= 0 || stat.st_size > 32 {
        return None;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    file.seek(SeekFrom::Start(0)).ok()?;
    if file.read(&mut bytes).ok() != Some(bytes.len()) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

fn path_reopen(dir: &File, name: &str) -> OpenBody {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_PATH_OPEN").is_some() {
        return OpenBody::Untouched;
    }
    let Some(mut file) = open_kept(dir, name) else {
        return OpenBody::Untouched;
    };
    rewrite_kept(&mut file)
}

fn restore(dir: &File, name: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_REPAIR_RESTORE").is_some() {
        return false;
    }
    let hold = hold_name(name);
    renameat_with(dir, hold.as_str(), dir, name, RenameFlags::empty()).is_ok()
        && super::super::sync_directory(dir)
}

fn relation(dir: &File, name: &str) -> Hold {
    let Ok(named) = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return Hold::Unreadable;
    };
    let hold = hold_name(name);
    match statat(dir, hold.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Hold::Absent,
        Err(_) => Hold::Unreadable,
        Ok(saved) if saved.st_dev == named.st_dev && saved.st_ino == named.st_ino => Hold::Same,
        Ok(_) => Hold::Different,
    }
}

fn hold_name(name: &str) -> String {
    format!("{name}.hold")
}

pub(super) fn next_id(dir: &File, kind: &str, case: &str, previous: u64) -> Option<u64> {
    let occupied = match read_hold_id(dir, &hold_name(&super::record_name(kind, case))) {
        HoldRead::Absent => 0,
        HoldRead::Id(id) => id,
        HoldRead::Failed => return None,
    };
    previous.max(occupied).checked_add(1)
}

pub(super) fn reserves(dir: &File, kind: &str, case: &str, id: u64) -> bool {
    match read_hold_id(dir, &hold_name(&super::record_name(kind, case))) {
        HoldRead::Id(held) => held == id,
        HoldRead::Failed => true,
        HoldRead::Absent => false,
    }
}

enum HoldRead {
    Absent,
    Id(u64),
    Failed,
}

fn read_hold_id(dir: &File, name: &str) -> HoldRead {
    match open_hold(dir, name) {
        Err(Errno::NOENT) => HoldRead::Absent,
        Err(_) => HoldRead::Failed,
        Ok(fd) => match id_bytes(File::from(fd)) {
            Some(id) => HoldRead::Id(id),
            None => HoldRead::Failed,
        },
    }
}

pub(super) fn open_named(dir: &File, name: &str) -> Result<rustix::fd::OwnedFd, Errno> {
    #[cfg(test)]
    if hooks::fail_visible_done(dir, name) {
        return Err(Errno::IO);
    }
    let fd = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    // A mode of zero, or a failed mode check, is not a readable record.
    match record_stat(&fd) {
        Ok(stat) if stat.st_mode & 0o777 != 0 => Ok(fd),
        _ => Err(Errno::IO),
    }
}

fn record_stat(fd: &rustix::fd::OwnedFd) -> Result<rustix::fs::Stat, Errno> {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_RECORD_STAT").is_some() {
        return Err(Errno::IO);
    }
    fstat(fd)
}

fn open_hold(dir: &File, name: &str) -> Result<rustix::fd::OwnedFd, Errno> {
    #[cfg(test)]
    if hooks::fail_hold_id_read() {
        return Err(Errno::IO);
    }
    let fd = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    // A mode of zero, or a failed mode check, is not an id. A
    // privileged open of that hold must not allocate the next one.
    match hold_mode(&fd) {
        Ok(mode) if mode & 0o777 != 0 => Ok(fd),
        _ => Err(Errno::IO),
    }
}

fn hold_mode(fd: &rustix::fd::OwnedFd) -> Result<u32, Errno> {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_HOLD_MODE_ZERO").is_some() {
        return Ok(0);
    }
    Ok(fstat(fd)?.st_mode)
}

fn same_attempt(dir: &File, name: &str) -> bool {
    matches!(
        (record_id(dir, name), record_id(dir, &hold_name(name))),
        (Some(current), Some(saved)) if current == saved
    )
}

fn record_id(dir: &File, name: &str) -> Option<u64> {
    let fd = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    // Mode zero is not an id, even when the bytes can still be read.
    // A same-attempt check must not publish from it.
    let mode = hold_mode(&fd).ok()?;
    if mode & 0o777 == 0 {
        return None;
    }
    id_bytes(File::from(fd))
}

fn id_bytes(mut file: File) -> Option<u64> {
    let stat = fstat(&file).ok()?;
    if stat.st_size <= 0 || stat.st_size > 32 {
        return None;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    if file.read(&mut bytes).ok()? != bytes.len() {
        return None;
    }
    let text = std::str::from_utf8(&bytes).ok()?;
    let rest = text
        .strip_prefix("done ")
        .or_else(|| text.strip_prefix("open "))?;
    let rest = rest.strip_suffix('\n')?;
    let id = rest.parse::<u64>().ok()?;
    if id < 1 || rest != id.to_string() {
        return None;
    }
    Some(id)
}
