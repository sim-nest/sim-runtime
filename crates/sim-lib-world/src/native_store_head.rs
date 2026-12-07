// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, RenameFlags, fchmod, flock, fstat, renameat_with,
    statat,
};
use sha2::{Digest, Sha256};

const HEAD: &str = "head";
const SEAL: &str = "seal";
const PUB_LEN: usize = 64;

pub(super) struct Parsed {
    pub(super) dev: u64,
    pub(super) ino: u64,
    pub(super) generation: String,
    pub(super) laws: Vec<String>,
}

pub(super) enum HeadPut {
    Durable,
    Absent,
    Unconfirmed,
    Rejected,
    Changed,
    /// A removal is partial or not durable. The prior ledger stays.
    Unsynced,
}

pub(super) fn fresh_id() -> Option<String> {
    let mut bytes = [0_u8; 32];
    let mut file = File::open("/dev/urandom").ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(super::hex_bytes(&bytes))
}

pub(super) fn encode(
    dev: u64,
    ino: u64,
    generation_id: &str,
    id: &str,
    laws: &[String],
) -> Option<Vec<u8>> {
    if !super::stage::lower_hex(id) || !super::stage::lower_hex(generation_id) {
        return None;
    }
    let mut bytes = Vec::new();
    bytes.extend(format!("pub {id}\nlock {dev} {ino} {generation_id}\n").as_bytes());
    for law in laws {
        bytes.extend(law.as_bytes());
        bytes.push(b'\n');
    }
    (bytes.len() <= super::LEDGER_LIMIT as usize).then_some(bytes)
}

pub(super) fn parse(bytes: &[u8]) -> Option<Parsed> {
    if bytes.is_empty()
        || bytes.len() > super::LEDGER_LIMIT as usize
        || !bytes.ends_with(b"\n")
        || bytes.contains(&b'\r')
    {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines();
    let id = lines.next()?.strip_prefix("pub ")?;
    if !super::stage::lower_hex(id) {
        return None;
    }
    let mut lock = lines.next()?.split(' ');
    if lock.next()? != "lock" {
        return None;
    }
    let dev = lock.next()?.parse::<u64>().ok()?;
    let ino = lock.next()?.parse::<u64>().ok()?;
    let generation_id = lock.next()?;
    if !super::stage::lower_hex(generation_id) || lock.next().is_some() {
        return None;
    }
    let mut laws = Vec::new();
    for line in lines {
        let (kind, case) = line.split_once('-')?;
        if !super::law(kind, case)
            || format!("{kind}-{case}") != line
            || laws.iter().any(|item| item == line)
        {
            return None;
        }
        laws.push(line.to_owned());
    }
    let mut sorted = laws.clone();
    sorted.sort();
    (sorted == laws).then_some(Parsed {
        dev,
        ino,
        generation: generation_id.to_owned(),
        laws,
    })
}

pub(super) enum GenerationRead {
    Ready(String),
    Invalid,
    Unreadable,
}

pub(super) enum LockMatch {
    Yes,
    No,
    Different,
    Unreadable,
}

pub(super) fn generation(lock: &File) -> Option<String> {
    match read_generation(lock) {
        GenerationRead::Ready(id) => Some(id),
        GenerationRead::Invalid | GenerationRead::Unreadable => None,
    }
}

fn seal_generation(lock: &File) -> Option<String> {
    #[cfg(test)]
    if super::hooks::fail_post_seal_generation() {
        return None;
    }
    #[cfg(test)]
    super::hooks::rewrite_seal_generation(lock);
    generation(lock)
}

pub(super) fn read_generation(lock: &File) -> GenerationRead {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_LOCK_READ").is_some() {
        return GenerationRead::Unreadable;
    }
    let Ok(stat) = fstat(lock) else {
        return GenerationRead::Unreadable;
    };
    if !FileType::from_raw_mode(stat.st_mode).is_file()
        || super::mode_bits(stat.st_mode) != 0o600
        || stat.st_nlink != 1
        || stat.st_size != (PUB_LEN + 1) as i64
    {
        return GenerationRead::Invalid;
    }
    let mut owned = match lock.try_clone() {
        Ok(file) => file,
        Err(_) => return GenerationRead::Unreadable,
    };
    if owned.seek(SeekFrom::Start(0)).is_err() {
        return GenerationRead::Unreadable;
    }
    let mut bytes = vec![0_u8; PUB_LEN + 1];
    match owned.read(&mut bytes) {
        Ok(n) if n == bytes.len() => {}
        _ => return GenerationRead::Unreadable,
    }
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return GenerationRead::Invalid;
    };
    let Some(id) = text.strip_suffix('\n') else {
        return GenerationRead::Invalid;
    };
    if super::stage::lower_hex(id) {
        #[cfg(test)]
        if super::hooks::repeated_generation_fails(id) {
            return GenerationRead::Unreadable;
        }
        GenerationRead::Ready(id.to_owned())
    } else {
        GenerationRead::Invalid
    }
}

pub(super) fn match_lock(lock: &File, dev: u64, ino: u64, generation_id: &str) -> LockMatch {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_GENERATION_MATCH").is_some() {
        return LockMatch::Unreadable;
    }
    let Ok(stat) = fstat(lock) else {
        return LockMatch::Unreadable;
    };
    if stat.st_dev != dev || stat.st_ino != ino {
        return LockMatch::No;
    }
    match read_generation(lock) {
        GenerationRead::Ready(id) if id == generation_id => LockMatch::Yes,
        GenerationRead::Ready(_) => LockMatch::Different,
        GenerationRead::Invalid => LockMatch::No,
        GenerationRead::Unreadable => LockMatch::Unreadable,
    }
}

pub(super) fn ensure_ready_lock(dir: &File) -> Option<()> {
    if super::lock_ready(dir) {
        return Some(());
    }
    #[cfg(test)]
    super::hooks::plant_ready_lock(dir);
    if super::lock_ready(dir) {
        return Some(());
    }
    if let Some(existing) = super::open_lock(dir) {
        flock(&existing, FlockOperation::LockExclusive).ok()?;
        #[cfg(test)]
        super::hooks::replace_lock_after_flock(dir);
        let opened = fstat(&existing).ok()?;
        let named = statat(dir, ".lock", AtFlags::SYMLINK_NOFOLLOW).ok()?;
        if opened.st_dev != named.st_dev || opened.st_ino != named.st_ino {
            return super::lock_ready(dir).then_some(());
        }
        match read_generation(&existing) {
            GenerationRead::Ready(_) => {
                if !super::sync_lock_file(&existing) {
                    return None;
                }
                return match read_generation(&existing) {
                    GenerationRead::Ready(_) => Some(()),
                    GenerationRead::Invalid | GenerationRead::Unreadable => None,
                };
            }
            GenerationRead::Unreadable => return None,
            GenerationRead::Invalid => {
                if rewrite_lock(&existing, dir) {
                    return Some(());
                }

                let Ok(opened) = fstat(&existing) else {
                    return None;
                };
                let Ok(named) = statat(dir, ".lock", AtFlags::SYMLINK_NOFOLLOW) else {
                    return None;
                };
                if opened.st_dev == named.st_dev && opened.st_ino == named.st_ino {
                    return None;
                }
                return super::lock_ready(dir).then_some(());
            }
        }
    }
    install_lock(dir)
}

fn rewrite_lock(file: &File, dir: &File) -> bool {
    let Ok(stat) = fstat(file) else {
        return false;
    };
    if !FileType::from_raw_mode(stat.st_mode).is_file() || stat.st_nlink != 1 {
        return false;
    }
    if fchmod(file, Mode::from_raw_mode(0o600)).is_err() {
        return false;
    }
    let Some(generation_id) = fresh_id() else {
        return false;
    };
    let text = format!("{generation_id}\n");
    let mut owned = match file.try_clone() {
        Ok(file) => file,
        Err(_) => return false,
    };
    if owned.seek(SeekFrom::Start(0)).is_err()
        || owned.set_len(0).is_err()
        || owned.write_all(text.as_bytes()).is_err()
        || !super::sync_lock_file(&owned)
        || !super::sync_directory(dir)
    {
        return false;
    }
    let Ok(opened) = fstat(file) else {
        return false;
    };
    let Ok(named) = statat(dir, ".lock", AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    opened.st_dev == named.st_dev
        && opened.st_ino == named.st_ino
        && matches!(read_generation(file), GenerationRead::Ready(_))
}

fn install_lock(dir: &File) -> Option<()> {
    let temp = super::temp_name();
    let mut file = super::exclusive_create(dir, &temp)?;
    let generation_id = fresh_id()?;
    let text = format!("{generation_id}\n");
    if file.write_all(text.as_bytes()).is_err()
        || !super::sync_file(&file)
        || !super::sync_directory(dir)
    {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return None;
    }
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_EXIT_BEFORE_LOCK").is_some() {
        std::process::exit(91);
    }
    if renameat_with(dir, temp.as_str(), dir, ".lock", RenameFlags::NOREPLACE).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return super::lock_ready(dir).then_some(());
    }
    if !super::sync_directory(dir) {
        return None;
    }
    super::lock_ready(dir).then_some(())
}

pub(super) fn digest_of(bytes: &[u8]) -> String {
    digest(bytes)
}

pub(super) fn publish_head(
    dir: &File,
    lock: &File,
    ledger: &[u8],
    kind: &str,
    case: &str,
) -> HeadPut {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_EXIT_BEFORE_HEAD").is_some() {
        std::process::exit(91);
    }
    let text = format!("sha256 {}\n", digest(ledger));
    let temp = super::temp_name();
    #[cfg(test)]
    super::hooks::arm_create_stat("SIM_WORLD_NATIVE_FAIL_CREATE_STAT");
    #[cfg(test)]
    super::hooks::arm_create_open();
    let mut file = match super::dir::open_exclusive(dir, &temp) {
        super::dir::FreshCreate::Created(file) => file,
        super::dir::FreshCreate::Retained => return HeadPut::Unsynced,
        super::dir::FreshCreate::Absent => return HeadPut::Absent,
    };
    if file.write_all(text.as_bytes()).is_err()
        || !super::sync_file(&file)
        || !super::sync_directory(dir)
    {
        return removed_temp(dir, &temp, &file);
    }
    if !super::lock_bound(dir, lock) {
        return removed_temp(dir, &temp, &file);
    }
    #[cfg(test)]
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD", false);
    if !super::lock_bound(dir, lock) {
        return removed_temp(dir, &temp, &file);
    }
    if renameat_with(dir, temp.as_str(), dir, HEAD, RenameFlags::empty()).is_err() {
        return removed_temp(dir, &temp, &file);
    }
    #[cfg(test)]
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_DETACH_AFTER_HEAD", true);
    let synced = head_directory_synced(dir);
    match super::lock_after_head(dir, lock) {
        super::LockHold::Same => {}
        super::LockHold::Replaced => return HeadPut::Rejected,
        super::LockHold::Unreadable => return released_head(dir, &file),
    }
    if !synced {
        #[cfg(test)]
        if super::hooks::fail_head_unlink() {
            return HeadPut::Unsynced;
        }
        if super::unlink_if_same(dir, HEAD, &file)
            && super::name_absent(dir, HEAD)
            && head_directory_synced(dir)
        {
            return HeadPut::Absent;
        }
        return HeadPut::Unsynced;
    }
    let installed = parse(ledger).map(|parsed| parsed.generation);
    publish_seal(dir, lock, &file, &text, kind, case, installed.as_deref())
}

fn publish_seal(
    dir: &File,
    lock: &File,
    head: &File,
    text: &str,
    kind: &str,
    case: &str,
    installed: Option<&str>,
) -> HeadPut {
    #[cfg(test)]
    if super::hooks::fail_seal_create() {
        return drop_head(dir, lock, head);
    }
    let temp = super::temp_name();
    #[cfg(test)]
    super::hooks::arm_create_stat("SIM_WORLD_NATIVE_FAIL_SEAL_CREATE_STAT");
    #[cfg(test)]
    super::hooks::arm_linked_open_fail();
    let mut file = match super::dir::open_exclusive(dir, &temp) {
        super::dir::FreshCreate::Created(file) => file,
        super::dir::FreshCreate::Retained => return HeadPut::Unsynced,
        super::dir::FreshCreate::Absent => return drop_head(dir, lock, head),
    };
    let failed = file.write_all(text.as_bytes()).is_err()
        || !super::sync_file(&file)
        || !super::sync_directory(dir)
        || seal_write_blocked();
    if failed {
        return drop_after_temp(dir, lock, head, &temp, &file);
    }
    match super::stage::pre_seal_hold(dir, lock) {
        super::LockHold::Same => {}
        super::LockHold::Replaced => {
            let _ = super::unlink_if_same(dir, &temp, &file);
            return HeadPut::Unconfirmed;
        }
        super::LockHold::Unreadable => {
            #[cfg(test)]
            super::hooks::arm_replace_during_sync();
            if !matches!(removed_temp(dir, &temp, &file), HeadPut::Absent) {
                return HeadPut::Unsynced;
            }
            if matches!(super::lock_hold(dir, lock), super::LockHold::Replaced) {
                return HeadPut::Unconfirmed;
            }
            return released_head(dir, head);
        }
    }
    #[cfg(test)]
    let skip_rename = super::hooks::fail_seal_rename();
    #[cfg(not(test))]
    let skip_rename = false;
    if skip_rename || renameat_with(dir, temp.as_str(), dir, SEAL, RenameFlags::empty()).is_err() {
        return drop_after_temp(dir, lock, head, &temp, &file);
    }
    if let Some(put) = post_seal_hold(dir, lock, head, &file) {
        return put;
    }
    let synced = seal_directory_synced(dir);
    if let Some(put) = post_seal_hold(dir, lock, head, &file) {
        return put;
    }
    if !synced {
        return put_cleared(dir, lock, head, &file, HeadPut::Absent);
    }
    let Some(expected) = text
        .strip_prefix("sha256 ")
        .and_then(|rest| rest.strip_suffix('\n'))
    else {
        return HeadPut::Unconfirmed;
    };
    let sealed = super::dir::read_named(dir, SEAL);
    if let Some(put) = post_seal_hold(dir, lock, head, &file) {
        return put;
    }
    if sealed.as_deref() != Some(expected) {
        return put_cleared(dir, lock, head, &file, HeadPut::Unconfirmed);
    }
    let generation_id = published_generation(dir, expected);
    let live = seal_generation(lock);
    if live.is_none() {
        return put_cleared(dir, lock, head, &file, HeadPut::Unconfirmed);
    }
    if installed.is_some_and(|id| live.as_deref() != Some(id)) {
        return HeadPut::Changed;
    }
    if generation_id.is_none() {
        return withdraw_held(dir, lock, head, &file);
    }
    if live.as_deref() != generation_id.as_deref() {
        return HeadPut::Changed;
    }
    match super::commit::finish_install(dir, lock, head, &file, kind, case, installed) {
        super::commit::Install::Ready => HeadPut::Durable,
        super::commit::Install::Changed => HeadPut::Changed,
        super::commit::Install::Replaced => HeadPut::Rejected,
        super::commit::Install::Rejected => {
            put_cleared(dir, lock, head, &file, HeadPut::Unconfirmed)
        }
    }
}

fn post_seal_hold(dir: &File, lock: &File, head: &File, seal: &File) -> Option<HeadPut> {
    #[cfg(test)]
    if super::hooks::fail_post_seal_lock_stat() {
        return Some(released(dir, lock, head, seal));
    }
    match super::lock_hold(dir, lock) {
        super::LockHold::Same => None,
        super::LockHold::Replaced => Some(HeadPut::Unconfirmed),
        super::LockHold::Unreadable => Some(released(dir, lock, head, seal)),
    }
}

fn released(dir: &File, lock: &File, head: &File, seal: &File) -> HeadPut {
    match super::stage::release_hold(dir, lock) {
        super::LockHold::Replaced => return HeadPut::Unconfirmed,
        super::LockHold::Same | super::LockHold::Unreadable => {}
    }
    #[cfg(test)]
    super::hooks::drop_seal_before_release(dir);
    // An already-absent seal still allows the head removal below.
    let seal_kept = !super::name_absent(dir, SEAL);
    if seal_kept && !(super::unlink_if_same(dir, SEAL, seal) && super::name_absent(dir, SEAL)) {
        return HeadPut::Unconfirmed;
    }
    #[cfg(test)]
    super::hooks::replace_lock_during_release(dir);
    // The head stays once the lock inode has changed. A stat error does not.
    match super::stage::release_hold(dir, lock) {
        super::LockHold::Replaced => return HeadPut::Unconfirmed,
        super::LockHold::Same | super::LockHold::Unreadable => {}
    }
    if !(super::unlink_if_same(dir, HEAD, head) && super::name_absent(dir, HEAD)) {
        return HeadPut::Unsynced;
    }
    if withdraw_synced(dir) {
        HeadPut::Absent
    } else {
        HeadPut::Unsynced
    }
}

fn released_head(dir: &File, head: &File) -> HeadPut {
    #[cfg(test)]
    if super::hooks::fail_head_unlink() {
        return HeadPut::Unsynced;
    }
    if super::release_new_head(dir, head) {
        return HeadPut::Absent;
    }
    if super::name_absent(dir, HEAD) {
        HeadPut::Unconfirmed
    } else {
        HeadPut::Unsynced
    }
}

fn drop_head(dir: &File, lock: &File, head: &File) -> HeadPut {
    let hold = super::stage::stat_hold(dir, lock, "SIM_WORLD_NATIVE_FAIL_DROP_HEAD_LOCK_STAT");
    if matches!(hold, super::LockHold::Replaced) {
        return HeadPut::Unconfirmed;
    }
    #[cfg(test)]
    if super::hooks::fail_head_unlink() {
        return HeadPut::Unsynced;
    }
    if !(super::unlink_if_same(dir, HEAD, head) && super::name_absent(dir, HEAD)) {
        return HeadPut::Unsynced;
    }
    #[cfg(test)]
    super::hooks::arm_drop_head_sync();
    if !super::sync_directory(dir) {
        return HeadPut::Unsynced;
    }
    #[cfg(test)]
    super::hooks::arm_lock_stat_off();
    match super::lock_hold(dir, lock) {
        super::LockHold::Replaced => HeadPut::Unsynced,
        super::LockHold::Same | super::LockHold::Unreadable => HeadPut::Absent,
    }
}

fn seal_write_blocked() -> bool {
    #[cfg(test)]
    {
        super::hooks::fail_seal_write()
    }
    #[cfg(not(test))]
    false
}

fn drop_after_temp(dir: &File, lock: &File, head: &File, name: &str, file: &File) -> HeadPut {
    if !matches!(removed_temp(dir, name, file), HeadPut::Absent) {
        return HeadPut::Unsynced;
    }
    drop_head(dir, lock, head)
}

fn removed_temp(dir: &File, name: &str, file: &File) -> HeadPut {
    if super::dir::temp_durably_removed(dir, name, file) {
        HeadPut::Absent
    } else {
        HeadPut::Unsynced
    }
}
fn withdraw_held(dir: &File, lock: &File, head: &File, seal: &File) -> HeadPut {
    if matches!(super::lock_hold(dir, lock), super::LockHold::Replaced) {
        return HeadPut::Unconfirmed;
    }
    #[cfg(test)]
    let _ = super::hooks::detach_before_head_withdraw(dir);
    #[cfg(test)]
    super::hooks::mark_withdraw_sync(dir);
    released(dir, lock, head, seal)
}

enum Clear {
    Synced,
    Unsynced,
    Stopped,
}

fn put_cleared(dir: &File, lock: &File, head: &File, seal: &File, _: HeadPut) -> HeadPut {
    match clear_live_receipts(dir, lock, head, seal) {
        Clear::Synced => HeadPut::Absent,
        Clear::Unsynced => HeadPut::Unsynced,
        Clear::Stopped => HeadPut::Unconfirmed,
    }
}

fn receipt_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    if super::hooks::standing_lock_unreadable() {
        return super::LockHold::Unreadable;
    }
    super::lock_hold(dir, lock)
}

fn clear_live_receipts(dir: &File, lock: &File, head: &File, seal: &File) -> Clear {
    // A replaced lock stops. A stat error still withdraws through the held fds.
    if matches!(receipt_hold(dir, lock), super::LockHold::Replaced) {
        return Clear::Stopped;
    }
    #[cfg(test)]
    super::hooks::drop_seal_before_clear(dir);
    let seal_kept = !super::name_absent(dir, SEAL);
    #[cfg(test)]
    if seal_kept && super::hooks::fail_seal_unlink() {
        return Clear::Stopped;
    }
    if seal_kept && !(super::unlink_if_same(dir, SEAL, seal) && super::name_absent(dir, SEAL)) {
        return Clear::Stopped;
    }
    if matches!(receipt_hold(dir, lock), super::LockHold::Replaced) {
        return Clear::Stopped;
    }
    #[cfg(test)]
    if super::hooks::fail_head_unlink() {
        return Clear::Unsynced;
    }
    if !(super::unlink_if_same(dir, HEAD, head) && super::name_absent(dir, HEAD)) {
        return Clear::Unsynced;
    }
    #[cfg(test)]
    super::hooks::replace_after_receipt_unlink(dir);
    #[cfg(test)]
    super::hooks::mark_withdraw_sync(dir);
    if !withdraw_synced(dir) {
        return Clear::Unsynced;
    }
    if matches!(receipt_hold(dir, lock), super::LockHold::Replaced) {
        return Clear::Stopped;
    }
    if super::name_absent(dir, SEAL) && super::name_absent(dir, HEAD) {
        Clear::Synced
    } else {
        Clear::Stopped
    }
}

fn withdraw_synced(dir: &File) -> bool {
    #[cfg(test)]
    if super::hooks::fail_withdraw_directory_sync() {
        return false;
    }
    super::sync_directory(dir)
}

fn published_generation(dir: &File, expected: &str) -> Option<String> {
    #[cfg(test)]
    if super::hooks::fail_published_generation() {
        return None;
    }
    let super::LedgerRead::Present(bytes) = super::read_ledger(dir)? else {
        return None;
    };
    let parsed = parse(&bytes)?;
    (digest(&bytes) == expected).then_some(parsed.generation)
}

fn seal_directory_synced(dir: &File) -> bool {
    #[cfg(test)]
    if super::hooks::seal_directory_blocked(dir) {
        return false;
    }
    super::sync_directory(dir)
}

fn head_directory_synced(dir: &File) -> bool {
    #[cfg(test)]
    if super::hooks::fail_head_directory_sync() {
        return false;
    }
    super::sync_directory(dir)
}

fn digest(bytes: &[u8]) -> String {
    super::hex_bytes(Sha256::digest(bytes).as_slice())
}
