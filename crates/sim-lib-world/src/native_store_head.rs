// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Publication receipt for one native ledger install.
//!
//! Each install carries a fresh publication id inside the ledger bytes.
//! The head and the seal name the SHA-256 of those bytes. The lock line
//! also carries the lock file's generation. A later process accepts a law
//! only when the seal matches the head, the generation still matches, and
//! the writer finished the directory sync. A new install never reuses that
//! id or that generation.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, RenameFlags, fchmod, flock, fstat, openat,
    renameat_with, statat,
};
use rustix::io::Errno;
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
}

pub(super) fn fresh_id() -> Option<String> {
    let mut bytes = [0_u8; 32];
    let mut file = File::open("/dev/urandom").ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(hex(&bytes))
}

pub(super) fn encode(
    dev: u64,
    ino: u64,
    generation_id: &str,
    id: &str,
    laws: &[String],
) -> Option<Vec<u8>> {
    if !lower_hex(id) || !lower_hex(generation_id) {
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
    if !lower_hex(id) {
        return None;
    }
    let mut lock = lines.next()?.split(' ');
    if lock.next()? != "lock" {
        return None;
    }
    let dev = lock.next()?.parse::<u64>().ok()?;
    let ino = lock.next()?.parse::<u64>().ok()?;
    let generation_id = lock.next()?;
    if !lower_hex(generation_id) || lock.next().is_some() {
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
    Unreadable,
}

pub(super) fn generation(lock: &File) -> Option<String> {
    match read_generation(lock) {
        GenerationRead::Ready(id) => Some(id),
        GenerationRead::Invalid | GenerationRead::Unreadable => None,
    }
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
    if lower_hex(id) {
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
        GenerationRead::Ready(_) | GenerationRead::Invalid => LockMatch::No,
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
                // The bytes just written may still be only in cache.
                // The same inode is not durable. A different name can be.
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

pub(super) fn publish_head(dir: &File, lock: &File, ledger: &[u8]) -> HeadPut {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_EXIT_BEFORE_HEAD").is_some() {
        std::process::exit(91);
    }
    let text = format!("sha256 {}\n", digest(ledger));
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return HeadPut::Absent;
    };
    if file.write_all(text.as_bytes()).is_err()
        || !super::sync_file(&file)
        || !super::sync_directory(dir)
    {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Absent;
    }
    if !super::lock_bound(dir, lock) {
        return HeadPut::Absent;
    }
    detach_before_head_rename(dir);
    if !super::lock_bound(dir, lock) {
        return HeadPut::Absent;
    }
    if renameat_with(dir, temp.as_str(), dir, HEAD, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Absent;
    }
    detach_after_head_rename(dir);
    let synced = head_directory_synced(dir);
    if !super::lock_bound(dir, lock) {
        return HeadPut::Rejected;
    }
    if !synced {
        if super::unlink_if_same(dir, HEAD, &file) && name_absent(dir, HEAD) {
            let _ = head_directory_synced(dir);
            return HeadPut::Absent;
        }
        return HeadPut::Unconfirmed;
    }
    publish_seal(dir, lock, &file, &text)
}

fn publish_seal(dir: &File, lock: &File, head: &File, text: &str) -> HeadPut {
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return HeadPut::Unconfirmed;
    };
    if file.write_all(text.as_bytes()).is_err()
        || !super::sync_file(&file)
        || !super::sync_directory(dir)
    {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Unconfirmed;
    }
    if !super::lock_bound(dir, lock) {
        return HeadPut::Unconfirmed;
    }
    if renameat_with(dir, temp.as_str(), dir, SEAL, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Unconfirmed;
    }
    if !super::lock_bound(dir, lock) {
        return HeadPut::Unconfirmed;
    }
    let synced = seal_directory_synced(dir);
    if !super::lock_bound(dir, lock) {
        return HeadPut::Unconfirmed;
    }
    if !synced {
        // The head is already published. Rollback of an absent ledger
        // must not leave that head as the only receipt.
        return if clear_live_receipts(dir, lock, head, &file) {
            HeadPut::Absent
        } else {
            HeadPut::Unconfirmed
        };
    }
    let Some(expected) = text
        .strip_prefix("sha256 ")
        .and_then(|rest| rest.strip_suffix('\n'))
    else {
        return HeadPut::Unconfirmed;
    };
    let sealed = read_named(dir, SEAL);
    if !super::lock_bound(dir, lock) {
        return HeadPut::Unconfirmed;
    }
    if sealed.as_deref() != Some(expected) {
        // The seal name was published, but this process did not read it.
        // Unlink through the descriptors already held. A later open can
        // fail while those descriptors are still live, and the receipts
        // would then survive rollback of an absent ledger.
        let _ = clear_live_receipts(dir, lock, head, &file);
        return HeadPut::Unconfirmed;
    }
    let Some(generation_id) = published_generation(dir, expected) else {
        // The receipts are installed, but this process did not read the
        // ledger. Leaving them would let a later process treat the failed
        // install as zero work. Do not remove them after the lock detaches.
        withdraw_unconfirmed(dir, lock);
        return HeadPut::Unconfirmed;
    };
    if generation(lock).as_deref() == Some(generation_id.as_str()) {
        HeadPut::Durable
    } else {
        HeadPut::Unconfirmed
    }
}

pub(super) fn withdraw_unconfirmed(dir: &File, lock: &File) {
    if !super::lock_bound(dir, lock) {
        return;
    }
    unlink_name(dir, SEAL);
    if !super::lock_bound(dir, lock) || detach_before_head_withdraw(dir) {
        return;
    }
    withdraw_head(dir);
    if !super::lock_bound(dir, lock) {
        return;
    }
    #[cfg(test)]
    mark_withdraw_sync(dir);
    let _ = super::sync_directory(dir);
}

fn clear_live_receipts(dir: &File, lock: &File, head: &File, seal: &File) -> bool {
    if !super::lock_bound(dir, lock) {
        return false;
    }
    if !(super::unlink_if_same(dir, SEAL, seal) && name_absent(dir, SEAL)) {
        return false;
    }
    if !super::lock_bound(dir, lock) {
        return false;
    }
    if !(super::unlink_if_same(dir, HEAD, head) && name_absent(dir, HEAD)) {
        return false;
    }
    if !super::lock_bound(dir, lock) {
        return false;
    }
    let _ = super::sync_directory(dir);
    name_absent(dir, SEAL) && name_absent(dir, HEAD)
}

fn unlink_name(dir: &File, name: &str) {
    #[cfg(test)]
    if super::hooks::withdraw_open_blocked() {
        return;
    }
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return;
    };
    let file = File::from(fd);
    let _ = super::unlink_if_same(dir, name, &file);
}

fn withdraw_head(dir: &File) {
    #[cfg(test)]
    if super::hooks::withdraw_open_blocked() {
        return;
    }
    let Ok(fd) = openat(
        dir,
        HEAD,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return;
    };
    let head = File::from(fd);
    let _ = super::unlink_if_same(dir, HEAD, &head);
}

fn detach_before_head_withdraw(dir: &File) -> bool {
    #[cfg(test)]
    {
        if std::env::var_os("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD_WITHDRAW").is_none() {
            return false;
        }
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return false;
        }
        let replacement = super::temp_name();
        if super::exclusive_create(dir, &replacement).is_none() {
            return false;
        }
        let _ = renameat_with(
            dir,
            replacement.as_str(),
            dir,
            ".lock",
            RenameFlags::empty(),
        );
        true
    }
    #[cfg(not(test))]
    {
        let _ = dir;
        false
    }
}

#[cfg(test)]
fn mark_withdraw_sync(dir: &File) {
    use std::io::Write;
    if std::env::var_os("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC").is_none() {
        return;
    }
    let Some(mut file) = super::exclusive_create(dir, "withdraw-synced") else {
        return;
    };
    let _ = file.write_all(b"synced\n");
}

fn published_generation(dir: &File, expected: &str) -> Option<String> {
    let super::LedgerRead::Present(bytes) = super::read_ledger(dir)? else {
        return None;
    };
    let parsed = parse(&bytes)?;
    (digest(&bytes) == expected).then_some(parsed.generation)
}

fn seal_directory_synced(dir: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC").is_some() {
        return false;
    }
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_DETACH_DURING_SEAL_SYNC").is_some() {
        static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let replacement = super::temp_name();
            if super::exclusive_create(dir, &replacement).is_some() {
                let _ = renameat_with(
                    dir,
                    replacement.as_str(),
                    dir,
                    ".lock",
                    RenameFlags::empty(),
                );
            }
            return false;
        }
    }
    super::sync_directory(dir)
}

fn head_directory_synced(dir: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC").is_some() {
        return false;
    }
    super::sync_directory(dir)
}

fn detach_after_head_rename(dir: &File) {
    #[cfg(test)]
    {
        if std::env::var_os("SIM_WORLD_NATIVE_DETACH_AFTER_HEAD").is_none() {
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

fn detach_before_head_rename(dir: &File) {
    #[cfg(test)]
    {
        if std::env::var_os("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD").is_none() {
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

fn digest(bytes: &[u8]) -> String {
    hex(Sha256::digest(bytes).as_slice())
}

fn lower_hex(id: &str) -> bool {
    id.len() == PUB_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn sync_reread(file: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_REREAD").is_some() {
        return false;
    }
    super::sync_file(file)
}

fn read_named(dir: &File, name: &str) -> Option<String> {
    let file = match openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => File::from(fd),
        Err(_) => return None,
    };
    let stat = fstat(&file).ok()?;
    if !FileType::from_raw_mode(stat.st_mode).is_file()
        || super::mode_bits(stat.st_mode) != 0o600
        || stat.st_nlink != 1
        || stat.st_size != 72
    {
        return None;
    }
    if !sync_reread(&file) {
        return None;
    }
    let mut bytes = vec![0_u8; 72];
    let mut owned = file.try_clone().ok()?;
    owned.read_exact(&mut bytes).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let id = text.strip_prefix("sha256 ")?.strip_suffix('\n')?;
    lower_hex(id).then(|| id.to_owned())
}

fn name_absent(dir: &File, name: &str) -> bool {
    match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => true,
        Ok(_) | Err(_) => false,
    }
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}
