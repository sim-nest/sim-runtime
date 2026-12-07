// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sealed payload and the previous sealed copy.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use rustix::fs::{AtFlags, Mode, OFlags, RenameFlags, fstat, openat, renameat_with, statat};
use rustix::io::Errno;

pub(super) const PRIMARY: (&str, &str, &str) = ("ledger", "head", "seal");
pub(super) const BAK: (&str, &str, &str) = ("ledger.bak", "head.bak", "seal.bak");

pub(super) struct Prior {
    pub(super) bytes: Vec<u8>,
    pub(super) laws: Vec<String>,
}

pub(super) enum Recover {
    Sealed,
    Open,
    Unreadable,
    Replaced,
}

pub(super) enum Seal {
    Match(Vec<u8>),
    Absent,
    Unreadable,
}

enum Body {
    Bytes(Vec<u8>),
    Absent,
    Unreadable,
}

pub(super) fn prior(dir: &File, lock: &File) -> Option<Prior> {
    let entry = entry_bytes(dir)?;
    match seal_of(dir, lock, PRIMARY) {
        Seal::Unreadable => return None,
        Seal::Match(bytes) => {
            let laws = super::head::parse(&bytes)?.laws;
            return Some(Prior { bytes, laws });
        }
        Seal::Absent => {}
    }
    match seal_of(dir, lock, BAK) {
        Seal::Unreadable => return None,
        Seal::Match(bytes) => {
            if !entry.is_empty() && super::head::parse(&entry).is_none() {
                return None;
            }
            let laws = super::head::parse(&bytes)?.laws;
            return Some(Prior { bytes: entry, laws });
        }
        Seal::Absent => {}
    }
    if entry.is_empty() {
        return receipts_absent(dir).then_some(Prior {
            bytes: Vec::new(),
            laws: Vec::new(),
        });
    }
    super::head::parse(&entry).is_some().then_some(Prior {
        bytes: entry,
        laws: Vec::new(),
    })
}

pub(super) fn hold(dir: &File, lock: &File) -> bool {
    match seal_of(dir, lock, PRIMARY) {
        Seal::Absent => true,
        Seal::Unreadable => false,
        Seal::Match(_) => {
            copy_name(dir, PRIMARY.0, BAK.0)
                && copy_name(dir, PRIMARY.1, BAK.1)
                && copy_name(dir, PRIMARY.2, BAK.2)
                && super::sync_directory(dir)
        }
    }
}

pub(super) fn laws(dir: &File, lock: &File) -> Option<(Vec<String>, String)> {
    if !super::sync_directory(dir) {
        return None;
    }
    let bytes = match seal_of(dir, lock, PRIMARY) {
        Seal::Match(bytes) => bytes,
        Seal::Unreadable => return None,
        Seal::Absent => match seal_of(dir, lock, BAK) {
            Seal::Match(bytes) => bytes,
            Seal::Absent | Seal::Unreadable => return None,
        },
    };
    let parsed = super::head::parse(&bytes)?;
    super::lock_bound(dir, lock).then_some((parsed.laws, parsed.generation))
}

pub(super) enum Observed {
    Sealed(Vec<String>, String),
    Open,
    Unreadable,
}

#[cfg(test)]
pub(super) fn arm_final_view_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW").is_some() {
        FINAL_VIEW_FAILS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
static FINAL_VIEW_FAILS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
fn consume_final_view_fail() -> bool {
    FINAL_VIEW_FAILS.swap(false, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
static STANDING_VIEW_FAILS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn arm_standing_view_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_STANDING_VIEW").is_some() {
        STANDING_VIEW_FAILS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
fn consume_standing_view_fail() -> bool {
    STANDING_VIEW_FAILS.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn primary_observed(dir: &File, lock: &File) -> Observed {
    #[cfg(test)]
    if consume_final_view_fail() || consume_standing_view_fail() {
        return Observed::Unreadable;
    }
    if !super::sync_directory(dir) {
        return Observed::Unreadable;
    }
    match seal_of(dir, lock, PRIMARY) {
        Seal::Unreadable => Observed::Unreadable,
        Seal::Absent => Observed::Open,
        Seal::Match(bytes) => match super::head::parse(&bytes) {
            Some(parsed) => Observed::Sealed(parsed.laws, parsed.generation),
            None => Observed::Unreadable,
        },
    }
}

pub(super) enum HeldView {
    Sealed(Vec<String>, String),
    GenerationChanged,
    Missing,
    Unreadable,
}

pub(super) enum HeldDecision {
    Ready,
    Changed,
    Rejected,
    Replaced,
}

pub(super) fn held_decision(
    dir: &File,
    lock: &File,
    head: &File,
    seal: &File,
    kind: &str,
    case: &str,
    installed: Option<&str>,
) -> HeldDecision {
    #[cfg(test)]
    arm_final_view_fail();
    #[cfg(test)]
    super::hooks::arm_final_marker_fail();
    #[cfg(test)]
    arm_receipt_reopen_fail();
    #[cfg(test)]
    super::hooks::arm_held_ledger_fail();
    #[cfg(test)]
    super::hooks::rewrite_generation_early(lock);
    let (entries, generation) = match held_view(dir, lock, head, seal, installed) {
        HeldView::Sealed(entries, generation) => (entries, generation),
        HeldView::GenerationChanged => return HeldDecision::Changed,
        HeldView::Missing | HeldView::Unreadable => return HeldDecision::Rejected,
    };
    let markers = !entries.is_empty()
        && entries
            .iter()
            .all(|entry| matches!(super::classify(dir, entry), super::MarkerKind::Committed));
    match (markers, post_marker_hold(dir, lock)) {
        (true, super::LockHold::Same) => {}
        (_, super::LockHold::Replaced) => return HeldDecision::Replaced,
        _ => return HeldDecision::Rejected,
    }
    #[cfg(test)]
    super::hooks::rewrite_generation(lock);
    match super::head::generation(lock) {
        Some(live) if live == generation => {}
        Some(_) => return HeldDecision::Changed,
        None => return HeldDecision::Rejected,
    }
    #[cfg(test)]
    arm_standing_view_fail();
    #[cfg(test)]
    super::hooks::extend_held_head(head);
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_HEAD_BEFORE_STANDING").is_some() {
        let _ = rustix::fs::unlinkat(dir, "head", AtFlags::empty());
    }
    match held_view(dir, lock, head, seal, installed) {
        HeldView::Unreadable => HeldDecision::Rejected,
        HeldView::GenerationChanged => HeldDecision::Changed,
        HeldView::Missing => standing_decision(dir, lock, &generation, false),
        HeldView::Sealed(entries, seen) => {
            let name = format!("{kind}-{case}");
            let matched = seen == generation
                && entries.iter().any(|entry| entry == &name)
                && matches!(super::classify(dir, &name), super::MarkerKind::Committed);
            standing_decision(dir, lock, &generation, matched)
        }
    }
}

fn standing_decision(dir: &File, lock: &File, generation: &str, matched: bool) -> HeldDecision {
    match standing_generation(lock) {
        super::head::GenerationRead::Ready(id) if id != generation => HeldDecision::Changed,
        super::head::GenerationRead::Ready(_) => match standing_lock(dir, lock) {
            super::LockHold::Replaced => HeldDecision::Replaced,
            super::LockHold::Same if matched => HeldDecision::Ready,
            _ => HeldDecision::Rejected,
        },
        _ => HeldDecision::Rejected,
    }
}

fn standing_lock(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    {
        super::dir::standing_lock_hold(dir, lock)
    }
    #[cfg(not(test))]
    super::lock_hold(dir, lock)
}

fn standing_generation(lock: &File) -> super::head::GenerationRead {
    #[cfg(test)]
    if super::hooks::fail_standing_generation() {
        return super::head::GenerationRead::Unreadable;
    }
    #[cfg(test)]
    super::hooks::rewrite_standing_generation(lock);
    super::head::read_generation(lock)
}

fn post_marker_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    super::hooks::replace_before_post_marker(dir);
    let hold = super::lock_hold(dir, lock);
    #[cfg(test)]
    if matches!(hold, super::LockHold::Replaced) {
        super::hooks::arm_lock_stat_off();
    }
    hold
}

pub(super) fn held_view(
    dir: &File,
    lock: &File,
    head: &File,
    seal: &File,
    installed: Option<&str>,
) -> HeldView {
    #[cfg(test)]
    if consume_final_view_fail() || consume_standing_view_fail() {
        return HeldView::Unreadable;
    }
    if !super::sync_directory(dir) {
        return HeldView::Unreadable;
    }
    let Some(head_bytes) = read_held(head) else {
        return HeldView::Unreadable;
    };
    let Some(seal_bytes) = read_held(seal) else {
        return HeldView::Unreadable;
    };
    if !held_name(dir, PRIMARY.1, head) || !held_name(dir, PRIMARY.2, seal) {
        return HeldView::Missing;
    }
    if head_bytes != seal_bytes {
        return HeldView::Missing;
    }
    #[cfg(test)]
    if super::hooks::held_ledger_blocked() {
        return moved_or_unreadable(lock, installed);
    }
    let Body::Bytes(ledger) = read_body(dir, PRIMARY.0) else {
        return moved_or_unreadable(lock, installed);
    };
    let receipt = format!("sha256 {}\n", super::head::digest_of(&ledger));
    if head_bytes != receipt.into_bytes() {
        return HeldView::Missing;
    }
    let Some(parsed) = super::head::parse(&ledger) else {
        return HeldView::Unreadable;
    };
    match super::head::match_lock(lock, parsed.dev, parsed.ino, &parsed.generation) {
        super::head::LockMatch::Yes => HeldView::Sealed(parsed.laws, parsed.generation),
        super::head::LockMatch::Different => HeldView::GenerationChanged,
        super::head::LockMatch::Unreadable => HeldView::Unreadable,
        super::head::LockMatch::No => generation_shift(lock, &parsed),
    }
}

fn generation_shift(lock: &File, parsed: &super::head::Parsed) -> HeldView {
    let Ok(stat) = fstat(lock) else {
        return HeldView::Unreadable;
    };
    if stat.st_dev != parsed.dev || stat.st_ino != parsed.ino {
        return HeldView::Missing;
    }
    match super::head::read_generation(lock) {
        super::head::GenerationRead::Ready(id) if id != parsed.generation => {
            HeldView::GenerationChanged
        }
        super::head::GenerationRead::Unreadable => HeldView::Unreadable,
        _ => HeldView::Missing,
    }
}

fn read_held(file: &File) -> Option<Vec<u8>> {
    let mut owned = file.try_clone().ok()?;
    owned.seek(SeekFrom::Start(0)).ok()?;
    let mut bytes = vec![0_u8; 72];
    owned.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn held_name(dir: &File, name: &str, file: &File) -> bool {
    let Ok(opened) = fstat(file) else {
        return false;
    };
    let Ok(named) = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) else {
        return false;
    };
    opened.st_dev == named.st_dev
        && opened.st_ino == named.st_ino
        && opened.st_size == 72
        && named.st_size == 72
        && super::private_file(&opened)
        && super::private_file(&named)
}

pub(super) fn primary_sealed(dir: &File, lock: &File) -> bool {
    matches!(seal_of(dir, lock, PRIMARY), Seal::Match(_))
}

pub(super) fn restore_primary_receipts(dir: &File, lock: &File) -> super::commit::LinePublish {
    use super::commit::LinePublish::{Failed, Replaced};
    if !super::lock_kept(dir, lock) {
        return Replaced;
    }
    match seal_of(dir, lock, PRIMARY) {
        Seal::Match(_) | Seal::Unreadable => return Failed,
        Seal::Absent => {}
    }
    let Body::Bytes(bytes) = read_body(dir, PRIMARY.0) else {
        return Failed;
    };
    let receipt = format!("sha256 {}\n", super::head::digest_of(&bytes));
    if !receipt_is(dir, BAK.1, receipt.as_bytes()) || !receipt_is(dir, BAK.2, receipt.as_bytes()) {
        return Failed;
    }
    if !copy_name(dir, BAK.1, PRIMARY.1) {
        return Failed;
    }
    #[cfg(test)]
    super::dir::replace_before_seal_copy(dir);
    if !super::lock_kept(dir, lock) {
        return Replaced;
    }
    #[cfg(test)]
    super::hooks::replace_named_lock(dir, "SIM_WORLD_NATIVE_DETACH_BEFORE_SEAL_RESTORE", false);
    if !super::lock_kept(dir, lock) {
        return Replaced;
    }
    if !copy_name(dir, BAK.2, PRIMARY.2) || !super::sync_directory(dir) {
        return Failed;
    }
    if !super::lock_kept(dir, lock) {
        return Replaced;
    }
    if !matches!(seal_of(dir, lock, PRIMARY), Seal::Match(_)) {
        return Failed;
    }
    Failed
}

fn receipt_is(dir: &File, name: &str, receipt: &[u8]) -> bool {
    matches!(read_body(dir, name), Body::Bytes(found) if found == receipt)
}

pub(super) fn recover(dir: &File, lock: &File) -> Recover {
    match seal_of(dir, lock, PRIMARY) {
        Seal::Match(_) => return Recover::Sealed,
        Seal::Unreadable => return Recover::Unreadable,
        Seal::Absent => {}
    }
    match seal_of(dir, lock, BAK) {
        Seal::Unreadable => Recover::Unreadable,
        Seal::Absent => Recover::Open,
        Seal::Match(_) => {
            #[cfg(test)]
            super::dir::replace_before_recover(dir);
            if !super::lock_kept(dir, lock) {
                return Recover::Replaced;
            }
            if !copy_name(dir, BAK.0, PRIMARY.0) {
                return Recover::Unreadable;
            }
            if !super::lock_kept(dir, lock) {
                return Recover::Replaced;
            }
            if !copy_name(dir, BAK.1, PRIMARY.1) {
                return Recover::Unreadable;
            }
            if !super::lock_kept(dir, lock) {
                return Recover::Replaced;
            }
            #[cfg(test)]
            super::hooks::replace_named_lock(
                dir,
                "SIM_WORLD_NATIVE_DETACH_BEFORE_RECOVER_SEAL",
                false,
            );
            if !super::lock_kept(dir, lock) {
                return Recover::Replaced;
            }
            if !copy_name(dir, BAK.2, PRIMARY.2) || !super::sync_directory(dir) {
                return Recover::Unreadable;
            }
            if !super::lock_kept(dir, lock) {
                return Recover::Replaced;
            }
            if matches!(seal_of(dir, lock, PRIMARY), Seal::Match(_)) {
                Recover::Sealed
            } else {
                Recover::Unreadable
            }
        }
    }
}

pub(super) fn receipts_absent(dir: &File) -> bool {
    [PRIMARY.1, PRIMARY.2, BAK.0, BAK.1, BAK.2]
        .into_iter()
        .all(|name| {
            matches!(
                statat(dir, name, rustix::fs::AtFlags::SYMLINK_NOFOLLOW),
                Err(Errno::NOENT)
            )
        })
}

fn entry_bytes(dir: &File) -> Option<Vec<u8>> {
    #[cfg(test)]
    if super::repair::cleanup_ledger_miss() {
        return None;
    }
    match super::read_ledger(dir)? {
        super::LedgerRead::Absent => Some(Vec::new()),
        super::LedgerRead::Present(bytes) => Some(bytes),
    }
}

pub(super) fn seal_of(dir: &File, lock: &File, names: (&str, &str, &str)) -> Seal {
    let bytes = match read_body(dir, names.0) {
        Body::Bytes(bytes) => bytes,
        Body::Absent => return Seal::Absent,
        Body::Unreadable => return Seal::Unreadable,
    };
    let head = match receipt_hex(dir, names.1) {
        Ok(text) => text,
        Err(state) => return state,
    };
    let seal = match receipt_hex(dir, names.2) {
        Ok(text) => text,
        Err(state) => return state,
    };
    if head != seal || head != super::head::digest_of(&bytes) {
        return Seal::Absent;
    }
    let Some(parsed) = super::head::parse(&bytes) else {
        return Seal::Absent;
    };
    match super::head::match_lock(lock, parsed.dev, parsed.ino, &parsed.generation) {
        super::head::LockMatch::Yes => Seal::Match(bytes),
        super::head::LockMatch::No | super::head::LockMatch::Different => Seal::Absent,
        super::head::LockMatch::Unreadable => Seal::Unreadable,
    }
}

fn receipt_hex(dir: &File, name: &str) -> Result<String, Seal> {
    let bytes = match read_body(dir, name) {
        Body::Bytes(bytes) => bytes,
        Body::Absent => return Err(Seal::Absent),
        Body::Unreadable => return Err(Seal::Unreadable),
    };
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Err(Seal::Absent);
    };
    let Some(id) = text
        .strip_prefix("sha256 ")
        .and_then(|rest| rest.strip_suffix('\n'))
    else {
        return Err(Seal::Absent);
    };
    if id.len() == 64
        && id
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        Ok(id.to_owned())
    } else {
        Err(Seal::Absent)
    }
}

fn copy_name(dir: &File, from: &str, to: &str) -> bool {
    let Body::Bytes(bytes) = read_body(dir, from) else {
        return false;
    };
    let temp = super::temp_name();
    let Some(mut file) = super::exclusive_create(dir, &temp) else {
        return false;
    };
    if file.write_all(&bytes).is_err() || !super::sync_file(&file) {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    if renameat_with(dir, temp.as_str(), dir, to, RenameFlags::empty()).is_err() {
        let _ = super::unlink_if_same(dir, &temp, &file);
        return false;
    }
    true
}

fn read_body(dir: &File, name: &str) -> Body {
    #[cfg(test)]
    if fail_seal_read() || receipt_reopen_blocked(name) {
        return Body::Unreadable;
    }
    let file = match openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => File::from(fd),
        Err(Errno::NOENT) => return Body::Absent,
        Err(_) => return Body::Unreadable,
    };
    let Ok(stat) = fstat(&file) else {
        return Body::Unreadable;
    };
    if !super::private_file(&stat) || stat.st_size < 0 || stat.st_size as u64 > super::LEDGER_LIMIT
    {
        return Body::Absent;
    }
    if !sync_body(&file, name) {
        return Body::Unreadable;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    let Ok(mut owned) = file.try_clone() else {
        return Body::Unreadable;
    };
    if owned.read_exact(&mut bytes).is_err() {
        return Body::Unreadable;
    }
    Body::Bytes(bytes)
}

fn sync_body(file: &File, name: &str) -> bool {
    #[cfg(test)]
    if fail_receipt_sync(name) {
        return false;
    }
    #[cfg(not(test))]
    let _ = name;
    super::sync_file(file)
}

#[cfg(test)]
fn fail_receipt_sync(name: &str) -> bool {
    if name != "head" && name != "seal" {
        return false;
    }
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_RECEIPT_SYNC").is_none() {
        return false;
    }
    static ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    !ONCE.swap(true, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
fn fail_seal_read() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_SEAL_READ").is_some()
}

#[cfg(test)]
static RECEIPT_REOPEN_FAILS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn arm_receipt_reopen_fail() {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_RECEIPT_REOPEN").is_some() {
        RECEIPT_REOPEN_FAILS.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(test)]
fn receipt_reopen_blocked(name: &str) -> bool {
    (name == "head" || name == "seal")
        && RECEIPT_REOPEN_FAILS.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn release_hold(dir: &File, lock: &File) -> super::LockHold {
    #[cfg(test)]
    if super::hooks::fail_withdraw_lock_stat() {
        return super::LockHold::Unreadable;
    }
    #[cfg(test)]
    drop_head_on_later_release(dir);
    super::lock_hold(dir, lock)
}

#[cfg(test)]
fn drop_head_on_later_release(dir: &File) {
    use std::sync::atomic::{AtomicU8, Ordering};
    if std::env::var_os("SIM_WORLD_NATIVE_DROP_HEAD_BEFORE_RELEASE").is_none() {
        return;
    }
    static CALLS: AtomicU8 = AtomicU8::new(0);
    if CALLS.fetch_add(1, Ordering::Relaxed) == 0 {
        return;
    }
    let _ = rustix::fs::unlinkat(dir, "head", AtFlags::empty());
}

pub(super) fn stat_hold(dir: &File, lock: &File, env: &str) -> super::LockHold {
    #[cfg(test)]
    if std::env::var_os(env).is_some() {
        return super::LockHold::Unreadable;
    }
    #[cfg(not(test))]
    let _ = env;
    super::lock_hold(dir, lock)
}

pub(super) fn lower_hex(id: &str) -> bool {
    let byte = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    id.len() == 64 && id.bytes().all(byte)
}

pub(super) fn seal_withdrawn(dir: &File, head: &File, seal: &File) -> bool {
    #[cfg(test)]
    let blocked = super::hooks::fail_seal_unlink();
    #[cfg(not(test))]
    let blocked = false;
    if !blocked && super::unlink_if_same(dir, "seal", seal) && super::name_absent(dir, "seal") {
        return true;
    }
    if matches!(
        super::spoil::spoil_same(dir, "seal", seal),
        super::spoil::Spoil::Kept
    ) {
        let _ = super::spoil::spoil_same(dir, "head", head);
    }
    false
}

fn moved_or_unreadable(lock: &File, installed: Option<&str>) -> HeldView {
    let Some(expected) = installed else {
        return HeldView::Unreadable;
    };
    match super::head::read_generation(lock) {
        super::head::GenerationRead::Ready(id) if id != expected => HeldView::GenerationChanged,
        _ => HeldView::Unreadable,
    }
}
