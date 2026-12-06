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
use std::io::{Read, Write};

use rustix::fs::{
    AtFlags, FileType, Mode, OFlags, RenameFlags, fstat, openat, renameat_with, statat,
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

pub(super) fn generation(lock: &File) -> Option<String> {
    let bytes = super::lock_bytes(lock)?;
    let text = std::str::from_utf8(&bytes).ok()?;
    let id = text.strip_suffix('\n')?;
    (lower_hex(id) && bytes.len() == PUB_LEN + 1).then(|| id.to_owned())
}

pub(super) fn matches_lock(lock: &File, dev: u64, ino: u64, generation_id: &str) -> bool {
    let Ok(stat) = fstat(lock) else {
        return false;
    };
    stat.st_dev == dev && stat.st_ino == ino && generation(lock).as_deref() == Some(generation_id)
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
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Absent;
    }
    detach_before_head_rename(dir);
    if !super::lock_bound(dir, lock) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Absent;
    }
    if renameat_with(dir, temp.as_str(), dir, HEAD, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Absent;
    }
    let synced = head_directory_synced(dir);
    if !super::lock_bound(dir, lock) {
        if super::unlink_if_same(dir, HEAD, &file) && name_absent(dir, HEAD) {
            let _ = head_directory_synced(dir);
            return HeadPut::Absent;
        }
        return HeadPut::Rejected;
    }
    if !synced {
        if super::unlink_if_same(dir, HEAD, &file) && name_absent(dir, HEAD) {
            let _ = head_directory_synced(dir);
            return HeadPut::Absent;
        }
        return HeadPut::Unconfirmed;
    }
    publish_seal(dir, lock, &text)
}

fn publish_seal(dir: &File, lock: &File, text: &str) -> HeadPut {
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return HeadPut::Unconfirmed;
    };
    if file.write_all(text.as_bytes()).is_err()
        || !super::sync_file(&file)
        || !super::sync_directory(dir)
        || !super::lock_bound(dir, lock)
    {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Unconfirmed;
    }
    if renameat_with(dir, temp.as_str(), dir, SEAL, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return HeadPut::Unconfirmed;
    }
    if !super::sync_directory(dir) || !super::lock_bound(dir, lock) {
        if super::unlink_if_same(dir, SEAL, &file) && name_absent(dir, SEAL) {
            let _ = super::sync_directory(dir);
            return HeadPut::Absent;
        }
        return HeadPut::Unconfirmed;
    }
    let Some(expected) = text
        .strip_prefix("sha256 ")
        .and_then(|rest| rest.strip_suffix('\n'))
    else {
        return HeadPut::Unconfirmed;
    };
    if read_named(dir, SEAL).as_deref() != Some(expected) || !super::lock_bound(dir, lock) {
        return HeadPut::Unconfirmed;
    }
    let Some(generation_id) = published_generation(dir, expected) else {
        return HeadPut::Unconfirmed;
    };
    if generation(lock).as_deref() == Some(generation_id.as_str()) {
        HeadPut::Durable
    } else {
        HeadPut::Unconfirmed
    }
}

fn published_generation(dir: &File, expected: &str) -> Option<String> {
    let super::LedgerRead::Present(bytes) = super::read_ledger(dir)? else {
        return None;
    };
    let parsed = parse(&bytes)?;
    (digest(&bytes) == expected).then_some(parsed.generation)
}

fn head_directory_synced(dir: &File) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC").is_some() {
        return false;
    }
    super::sync_directory(dir)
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
    if !super::sync_file(&file) {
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
