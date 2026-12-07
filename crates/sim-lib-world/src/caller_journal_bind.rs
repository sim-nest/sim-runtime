// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The staged generation a journal head names.

use std::cell::Cell;

use sim_kernel::Datum;
use sim_lib_journal::{HostDirJournalBackend, Journal};

thread_local! {
    static STAGED: Cell<Option<Staged>> = const { Cell::new(None) };
}

struct Staged {
    kind: String,
    case: String,
    name: String,
    digest: String,
}

pub(crate) fn clear_staged() {
    STAGED.with(|cell| cell.set(None));
}

pub(crate) fn remember(kind: &str, case: &str, name: &str, digest: &str) {
    STAGED.with(|cell| {
        cell.set(Some(Staged {
            kind: kind.to_owned(),
            case: case.to_owned(),
            name: name.to_owned(),
            digest: digest.to_owned(),
        }));
    });
}

pub(super) fn payload(kind: &str, case: &str, change: Option<&str>) -> Vec<u8> {
    let mut bytes = super::identity(kind, case, change);
    let Some(staged) = take_match(kind, case) else {
        return bytes;
    };
    bytes.push(b'\n');
    bytes.extend(staged.name.into_bytes());
    bytes.push(b'\n');
    bytes.extend(staged.digest.into_bytes());
    bytes
}

pub(super) fn names(
    journal: &Journal<HostDirJournalBackend>,
    kind: &str,
    case: &str,
    change: Option<&str>,
) -> bool {
    let Some(actual) = payload_bytes(journal) else {
        return false;
    };
    let expected = super::identity(kind, case, change);
    actual.as_slice() == expected.as_slice() || generation_suffix(&actual, &expected).is_some()
}

pub(crate) fn binding(kind: &str, case: &str) -> Option<(String, String)> {
    let super::Bind::Directory(root) = super::bind() else {
        return None;
    };
    crate::converge::native_store::open_state(&root, false)?;
    let dir = super::operation_dir(&root, kind, case, None);
    if !dir.is_dir() {
        return None;
    }
    let journal = super::open(&dir)?;
    let actual = payload_bytes(&journal)?;
    let expected = super::identity(kind, case, None);
    generation_suffix(&actual, &expected)
}

fn take_match(kind: &str, case: &str) -> Option<Staged> {
    STAGED.with(|cell| {
        let staged = cell.take();
        match staged {
            Some(found) if found.kind == kind && found.case == case => Some(found),
            other => {
                cell.set(other);
                None
            }
        }
    })
}

fn payload_bytes(journal: &Journal<HostDirJournalBackend>) -> Option<Vec<u8>> {
    let snapshot = journal.verified_snapshot().ok()?;
    let entries = snapshot.entries();
    if entries.len() != 1 {
        return None;
    }
    let entry = &entries[0];
    if entry.kind.as_qualified_str() != "world/caller" || entry.payloads.len() != 1 {
        return None;
    }
    let datum = snapshot.datum(&entry.payloads[0])?;
    exact_bytes(datum).map(<[u8]>::to_vec)
}

fn exact_bytes(datum: &Datum) -> Option<&[u8]> {
    let Datum::Node { tag, fields } = datum else {
        return None;
    };
    if tag.as_qualified_str() != "journal/exact-bytes-v1" || fields.len() != 1 {
        return None;
    }
    match &fields[0].1 {
        Datum::Bytes(bytes) => Some(bytes),
        _ => None,
    }
}

fn generation_suffix(payload: &[u8], identity: &[u8]) -> Option<(String, String)> {
    let rest = payload.strip_prefix(identity)?.strip_prefix(b"\n")?;
    let split = rest.iter().position(|byte| *byte == b'\n')?;
    let name = std::str::from_utf8(&rest[..split]).ok()?;
    let digest = std::str::from_utf8(&rest[split + 1..]).ok()?;
    (generation_name(name) && digest_hex(digest)).then(|| (name.to_owned(), digest.to_owned()))
}

fn generation_name(name: &str) -> bool {
    let mut parts = name.split('.');
    parts.next() == Some("")
        && parts.next() == Some("n")
        && digit_part(parts.next())
        && digit_part(parts.next())
        && parts.next().is_none()
}

fn digit_part(part: Option<&str>) -> bool {
    part.is_some_and(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn digest_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}
