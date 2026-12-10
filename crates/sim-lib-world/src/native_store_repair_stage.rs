// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Read a generation staged beside the shared ledger.

use std::fs::File;
use std::io::Read;

use rustix::fs::{Mode, OFlags, fstat, openat};

use crate::converge::caller_journal::Observation;

/// Checks the journal and the settlement witnesses at one locked store.
pub(crate) fn settled_delivery(call: &crate::converge::caller_journal::Operation<'_>) -> bool {
    settled_publication(call, None)
}

fn settled_publication(
    call: &crate::converge::caller_journal::Operation<'_>,
    expected: Option<&Observation>,
) -> bool {
    let Some(dir) = call.open_root() else {
        return false;
    };
    let Some(lock) = super::super::lock_file(&dir, false) else {
        return false;
    };
    if rustix::fs::flock(&dir, rustix::fs::FlockOperation::LockShared).is_err() {
        return false;
    }
    let publication = call.observe();
    let Observation::Owned(_, generation) = &publication else {
        return false;
    };
    if expected.is_some_and(|earlier| earlier != &publication) {
        return false;
    }
    #[cfg(test)]
    crate::converge::caller_journal::pause_publication("SIM_WORLD_NATIVE_PAUSE_REPLAY", "replay");
    super::super::synced_commit(&dir, &lock, "deliver", "native", generation.as_ref())
        && call.sync_journal()
        && call.observe() == publication
}

/// A named plain entry is its own settlement witness. A generation payload
/// additionally needs the sealed store. Keep the key and publication across
/// the lock transition required for a generation.
pub(crate) fn named_delivery(call: &crate::converge::caller_journal::Operation<'_>) -> Observation {
    let Some(dir) = call.open_root() else {
        return Observation::Unreadable;
    };
    if rustix::fs::flock(&dir, rustix::fs::FlockOperation::LockShared).is_err() {
        return Observation::Unreadable;
    }
    let publication = call.observe();
    match &publication {
        Observation::Owned(_, None) => {
            if call.sync_journal() {
                publication
            } else {
                Observation::Unreadable
            }
        }
        Observation::Owned(_, Some(_)) => {
            drop(dir);
            if settled_publication(call, Some(&publication)) {
                publication
            } else {
                Observation::Unreadable
            }
        }
        _ => publication,
    }
}

pub(crate) fn store_matches(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    entries: &[String],
    generation: Option<&(String, String)>,
) -> bool {
    match generation {
        Some((name, digest)) => matches!(
            staged_bound(dir, lock, kind, case, name, digest),
            GenerationCheck::Current
        ),
        None => entries
            .iter()
            .any(|entry| entry == &format!("{kind}-{case}")),
    }
}

pub(super) fn staged_law(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    parent: &Observation,
) -> bool {
    matches!(parent, Observation::Owned(_, Some((name, digest))) if matches!(
        staged_bound(dir, lock, kind, case, name, digest), GenerationCheck::Current
    ))
}

pub(crate) fn staged_unreadable(dir: &File, name: &str) -> bool {
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_STAGED_READ").is_some() {
        return true;
    }
    #[cfg(test)]
    if staged_read_budget() {
        return true;
    }
    if name.contains('/') || !name.starts_with(".n.") {
        return false;
    }
    let fd = match openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return false,
        Err(_) => return true,
    };
    let mut file = File::from(fd);
    let Ok(stat) = fstat(&file) else {
        return true;
    };
    if !super::super::private_file(&stat)
        || stat.st_size <= 0
        || stat.st_size as u64 > super::super::LEDGER_LIMIT
    {
        return true;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    file.read_exact(&mut bytes).is_err()
}

pub(crate) enum GenerationCheck {
    Current,
    Stale,
    Unverified,
}

pub(crate) fn staged_bound(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    name: &str,
    digest: &str,
) -> GenerationCheck {
    let Some(bytes) = read_staged(dir, name) else {
        return GenerationCheck::Unverified;
    };
    if super::super::head::digest_of(&bytes) != digest {
        return GenerationCheck::Unverified;
    }
    let Some(parsed) = super::super::head::parse(&bytes) else {
        return GenerationCheck::Unverified;
    };
    if !parsed
        .laws
        .iter()
        .any(|entry| entry == &format!("{kind}-{case}"))
    {
        return GenerationCheck::Unverified;
    }
    use super::super::head::LockMatch;
    match super::super::head::match_lock(lock, parsed.dev, parsed.ino, &parsed.generation) {
        LockMatch::Yes => GenerationCheck::Current,
        LockMatch::No | LockMatch::Different => GenerationCheck::Stale,
        LockMatch::Unreadable => GenerationCheck::Unverified,
    }
}

fn read_staged(dir: &File, name: &str) -> Option<Vec<u8>> {
    if name.contains('/') || !name.starts_with(".n.") {
        return None;
    }
    let mut file = File::from(
        openat(
            dir,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .ok()?,
    );
    let stat = fstat(&file).ok()?;
    if !super::super::private_file(&stat)
        || stat.st_size <= 0
        || stat.st_size as u64 > super::super::LEDGER_LIMIT
    {
        return None;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    file.read_exact(&mut bytes).ok()?;
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_TRACE_REPLAY").is_some() {
        println!("REPLAY_STAGE {name}");
    }
    Some(bytes)
}

#[cfg(test)]
fn staged_read_budget() -> bool {
    let Ok(root) = std::env::var("SIM_WORLD_NATIVE_DIR") else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(std::path::Path::new(&root).join("fail-staged-budget"))
    else {
        return false;
    };
    let Ok(limit) = text.trim().parse::<u32>() else {
        return false;
    };
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEEN: AtomicU32 = AtomicU32::new(0);
    SEEN.fetch_add(1, Ordering::Relaxed) < limit
}

pub(in super::super) fn staged_held(
    dir: &File,
    lock: &File,
    kind: &str,
    case: &str,
    parent: &Observation,
) -> bool {
    staged_law(dir, lock, kind, case, parent)
        && matches!(
            super::super::stage::seal_of(dir, lock, super::super::stage::PRIMARY),
            super::super::stage::Seal::Match(_)
        )
}
