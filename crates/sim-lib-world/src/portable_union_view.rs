// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Revision-fenced text of one portable phase-union run.
//!
//! A repeated open of the current body reuses that thread's admission. Catalog
//! and cold reads reuse the same published proof. A run whose admission is
//! retired before publication is not stored. Another thread runs its own
//! admission. A different body reruns each grounded leaf and is refused when
//! the verdicts, digests, captures, gaps, or request count disagree. Retiring
//! the admission makes the next open, catalog read, or cold read rerun those
//! leaves. The digest binds the retained deck.
//! The same body keeps the receipt detail, both decks, and both claim sets
//! as hex, so the cold record still holds those bytes. A malformed or
//! resigned body is not a proof.

use std::cell::{Cell, RefCell};

use sim_kernel::Datum;
#[cfg(test)]
use sim_lib_roadmap_runner::ProofLeaf;

use crate::WorldError;
use crate::provider;

pub(super) fn export(proof: &super::UnionProof) -> Result<String, WorldError> {
    seal(&body_of(proof)?)
}

pub(super) fn open(text: &str) -> Result<Option<super::Opened>, WorldError> {
    let Some(body) = unsigned_body(text) else {
        return Ok(None);
    };
    let Some(stated) = revision_token(text) else {
        return Ok(None);
    };
    if stated != revision_of(&body)? {
        return Ok(None);
    }
    if let Some(opened) = reuse(&body) {
        return Ok(Some(opened));
    }
    let live = super::execute()?;
    if let Some(opened) = reuse(&body) {
        return Ok(Some(opened));
    }
    if body != body_of(&live)? {
        return Ok(None);
    }
    let admission_requests = live.requests;
    Ok(Some(super::Opened {
        proof: live,
        admission_requests,
    }))
}

/// Drops this thread's remembered admission.
///
/// The next open, catalog read, or cold read reruns the grounded leaves.
pub(super) fn retire_admission() {
    EPOCH.with(|epoch| epoch.set(epoch.get().wrapping_add(1)));
    VERIFIED.with(|slot| *slot.borrow_mut() = None);
}

pub(super) fn epoch() -> u64 {
    EPOCH.with(Cell::get)
}

/// The proof published on this thread, while its admission epoch still matches.
pub(super) fn published_proof() -> Option<super::UnionProof> {
    let current = epoch();
    VERIFIED.with(|slot| {
        let slot = slot.borrow();
        let verified = slot.as_ref()?;
        (verified.epoch == current).then(|| verified.proof.clone())
    })
}

/// Stores `proof` on this thread when `sampled` is still the admission epoch.
///
/// A retirement after that sample leaves the proof unpublished.
pub(super) fn publish(sampled: u64, proof: &super::UnionProof) -> Result<(), WorldError> {
    let body = body_of(proof)?;
    if epoch() != sampled {
        return Ok(());
    }
    VERIFIED.with(|slot| {
        *slot.borrow_mut() = Some(Verified {
            epoch: sampled,
            body,
            proof: proof.clone(),
        });
    });
    Ok(())
}

#[cfg(test)]
pub(super) fn arm_retire_before_publish() {
    ARM_RETIRE.with(|flag| flag.set(true));
}

#[cfg(test)]
pub(super) fn retire_if_armed() {
    if ARM_RETIRE.with(|flag| flag.replace(false)) {
        retire_admission();
    }
}

struct Verified {
    epoch: u64,
    body: String,
    proof: super::UnionProof,
}

thread_local! {
    static EPOCH: Cell<u64> = const { Cell::new(0) };
    static VERIFIED: RefCell<Option<Verified>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    static ARM_RETIRE: Cell<bool> = const { Cell::new(false) };
}

fn reuse(body: &str) -> Option<super::Opened> {
    let epoch = epoch();
    VERIFIED.with(|slot| {
        let slot = slot.borrow();
        let verified = slot.as_ref()?;
        if verified.epoch != epoch || verified.body != body {
            return None;
        }
        Some(super::Opened {
            admission_requests: verified.proof.requests,
            proof: verified.proof.clone(),
        })
    })
}

fn body_of(proof: &super::UnionProof) -> Result<String, WorldError> {
    let mut parts = Vec::new();
    parts.push(super::HEADER.to_owned());
    push(&mut parts, "subject", &[&proof.subject])?;
    push(
        &mut parts,
        "denominator",
        &[&proof.leaves.len().to_string()],
    )?;
    push(&mut parts, "executed", &[&proof.executed.len().to_string()])?;
    push(&mut parts, "requests", &[&proof.requests.to_string()])?;
    push(
        &mut parts,
        "owner-commands",
        &[&proof.owner_commands.to_string()],
    )?;
    for gate in super::GATES {
        match gate.ground {
            super::Ground::Gap(reason) => push(&mut parts, "gap", &[gate.leaf, reason])?,
            super::Ground::Assay
            | super::Ground::Project
            | super::Ground::Plan
            | super::Ground::Observe
            | super::Ground::Service
            | super::Ground::Release
            | super::Ground::Deliver
            | super::Ground::Canary
            | super::Ground::Work
            | super::Ground::Author
            | super::Ground::Conduct
            | super::Ground::Qualify
            | super::Ground::Schedule
            | super::Ground::Converge
            | super::Ground::Fixed
            | super::Ground::Transact
            | super::Ground::Land
            | super::Ground::Recover
            | super::Ground::Bind
            | super::Ground::Operate
            | super::Ground::Journal
            | super::Ground::Normalize
            | super::Ground::Foreign
            | super::Ground::Evidence
            | super::Ground::Compile
            | super::Ground::Compare
            | super::Ground::Manifest
            | super::Ground::Promote
            | super::Ground::Fresh => {
                let Some(digest) = proof.digests.get(gate.leaf) else {
                    return Err(WorldError::Qualification(format!(
                        "proof view leaf {} has no digest",
                        gate.leaf
                    )));
                };
                let Some(retained) = proof.retained.get(gate.leaf) else {
                    return Err(WorldError::Qualification(format!(
                        "proof view leaf {} has no capture",
                        gate.leaf
                    )));
                };
                let mark = if proof.failures.iter().any(|leaf| leaf == gate.leaf) {
                    "fail"
                } else {
                    "pass"
                };
                let detail = hex_field(&retained.detail);
                let actual = hex_field(&retained.actual);
                let expected = hex_field(&retained.expected);
                let required = hex_field(&retained.required);
                let present = hex_field(&retained.present);
                push(
                    &mut parts,
                    mark,
                    &[
                        gate.leaf, digest, &detail, &actual, &expected, &required, &present,
                    ],
                )?;
            }
        }
    }
    Ok(parts.join(";"))
}

fn push(parts: &mut Vec<String>, kind: &str, fields: &[&str]) -> Result<(), WorldError> {
    if fields
        .iter()
        .any(|field| field.is_empty() || field.contains([';', ' ', '\n', '\r']))
    {
        return Err(WorldError::Qualification(
            "proof view field is empty".to_owned(),
        ));
    }
    let mut part = kind.to_owned();
    for field in fields {
        if field.is_empty() {
            return Err(WorldError::Qualification(
                "proof view field is empty".to_owned(),
            ));
        }
        part.push(' ');
        part.push_str(field);
    }
    parts.push(part);
    Ok(())
}

fn seal(body: &str) -> Result<String, WorldError> {
    let digest = revision_of(body)?;
    let Some((header, rest)) = body.split_once(';') else {
        return Err(WorldError::Qualification(
            "proof view body has no records".to_owned(),
        ));
    };
    if header != super::HEADER {
        return Err(WorldError::Qualification(
            "proof view body has the wrong header".to_owned(),
        ));
    }
    Ok(format!("{header};revision {digest};{rest}"))
}

fn revision_of(body: &str) -> Result<String, WorldError> {
    Ok(super::super::record::hex(
        &provider::content_id(Datum::String(body.to_owned()))?.bytes,
    ))
}

fn unsigned_body(text: &str) -> Option<String> {
    if text.is_empty() || text.contains(['\n', '\r']) {
        return None;
    }
    let mut revision = None;
    let mut parts = Vec::new();
    for part in text.split(';') {
        if part.is_empty() {
            return None;
        }
        if let Some(rest) = part.strip_prefix("revision ") {
            if revision.is_some() || !is_revision(rest) {
                return None;
            }
            revision = Some(rest);
            continue;
        }
        parts.push(part);
    }
    if revision.is_none() || parts.first().copied() != Some(super::HEADER) {
        return None;
    }
    Some(parts.join(";"))
}

fn revision_token(text: &str) -> Option<&str> {
    text.split(';').find_map(|part| {
        part.strip_prefix("revision ")
            .filter(|rest| is_revision(rest))
    })
}

fn is_revision(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn hex_field(text: &str) -> String {
    if text.is_empty() {
        "-".to_owned()
    } else {
        super::super::record::hex(text.as_bytes())
    }
}

#[cfg(test)]
const DECK_DETAIL: &str = "exact deck identity and required claims";

#[cfg(test)]
fn predicate(actual: &str, present: &str) -> ProofLeaf {
    ProofLeaf::SourceDeckPredicate {
        name: "phase/07".to_owned(),
        actual_deck: actual.to_owned(),
        expected_deck: "expected".to_owned(),
        required_claims: std::collections::BTreeSet::from(["conclusion/01".to_owned()]),
        present_claims: std::collections::BTreeSet::from([present.to_owned()]),
    }
}

#[cfg(test)]
fn reseal_replaced(text: &str, from: &str, to: &str) -> Result<Option<String>, WorldError> {
    let Some(body) = unsigned_body(text) else {
        return Ok(None);
    };
    if from.is_empty() || from == to || !body.contains(from) {
        return Ok(None);
    }
    Ok(Some(seal(&body.replacen(from, to, 1))?))
}

#[cfg(test)]
fn flip_hex(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().expect("hex");
    let flipped = if first == 'a' { 'b' } else { 'a' };
    format!("{flipped}{}", chars.as_str())
}

#[test]
fn a_repeated_open_reuses_the_live_body_and_a_changed_body_is_refused() {
    let before = crate::journal::calls_on_this_thread();
    let proof = super::execute().expect("union");
    let built = crate::journal::calls_on_this_thread();
    assert!(built > before);
    let view = export(&proof).expect("view");
    let opened = open(&view).expect("open").expect("admitted");
    assert_eq!(opened.proof, proof);
    assert_eq!(opened.admission_requests, proof.requests);
    assert_eq!(crate::journal::calls_on_this_thread(), built);
    let again = open(&view).expect("reuse").expect("reused");
    assert_eq!(again.proof, proof);
    assert_eq!(crate::journal::calls_on_this_thread(), built);

    let digest = proof.digests.get("phase/07").expect("assay digest");
    let forged = reseal_replaced(&view, digest, &flip_hex(digest))
        .expect("reseal")
        .expect("forged body");
    assert!(open(&forged).expect("forged open").is_none());
    let reran = crate::journal::calls_on_this_thread();
    assert!(reran > built);
    let restored = open(&view).expect("restore").expect("current body");
    assert_eq!(restored.proof.requests, proof.requests);
    assert_eq!(crate::journal::calls_on_this_thread(), reran);

    retire_admission();
    let retired = open(&view).expect("retired open").expect("still live");
    assert_eq!(retired.proof, restored.proof);
    assert!(crate::journal::calls_on_this_thread() > reran);
}

#[test]
fn a_retired_publication_is_dropped_and_another_thread_does_not_reuse_it() {
    let before = crate::journal::calls_on_this_thread();
    let proof = super::execute().expect("union");
    let built = crate::journal::calls_on_this_thread();
    assert!(built > before);
    let view = export(&proof).expect("view");
    let opened = open(&view).expect("open").expect("admitted");
    assert_eq!(opened.proof, proof);
    assert_eq!(opened.admission_requests, proof.requests);
    assert_eq!(crate::journal::calls_on_this_thread(), built);

    arm_retire_before_publish();
    let stale = super::execute().expect("run across retirement");
    assert_eq!(stale, proof);
    let dropped = crate::journal::calls_on_this_thread();
    assert!(dropped > built);
    let rerun = open(&view).expect("open after drop").expect("admitted");
    let reran = crate::journal::calls_on_this_thread();
    assert!(reran > dropped, "a dropped publication is not reused");
    assert_eq!(rerun.proof, proof);
    let reused = open(&view).expect("reuse").expect("reused");
    assert_eq!(reused.proof, proof);
    assert_eq!(crate::journal::calls_on_this_thread(), reran);

    let shared = view.clone();
    let expected = proof.requests;
    let other = std::thread::spawn(move || {
        let start = crate::journal::calls_on_this_thread();
        let opened = open(&shared).expect("other open").expect("other admitted");
        let ran = crate::journal::calls_on_this_thread();
        (
            opened.proof.requests,
            opened.admission_requests,
            ran > start,
        )
    })
    .join()
    .expect("other thread");
    assert_eq!(other.0, expected);
    assert_eq!(other.1, expected);
    assert!(other.2, "another thread does not reuse this admission");
    let still = open(&view).expect("still").expect("still reused");
    assert_eq!(still.proof, proof);
    assert_eq!(crate::journal::calls_on_this_thread(), reran);
}

#[test]
fn a_different_deck_changes_the_leaf_digest() {
    let passed =
        super::digest_of(&predicate("expected", "conclusion/01"), true, DECK_DETAIL).unwrap();
    let other_deck =
        super::digest_of(&predicate("other", "conclusion/01"), true, DECK_DETAIL).unwrap();
    let other_claim =
        super::digest_of(&predicate("expected", "conclusion/02"), true, DECK_DETAIL).unwrap();
    let owner_error = super::digest_of(
        &predicate("owner down", "conclusion/01"),
        false,
        DECK_DETAIL,
    )
    .unwrap();
    assert_eq!(passed.len(), 64);
    assert_ne!(passed, other_deck);
    assert_ne!(passed, other_claim);
    assert_ne!(passed, owner_error);
}

#[test]
fn the_view_keeps_the_deck_that_ran() {
    let proof = super::execute().unwrap();
    let view = export(&proof).unwrap();
    let stored = proof.digests.get("phase/07").expect("assay digest");
    let (actual, expected, required, present) = super::assay_decks().unwrap();
    let leaf = ProofLeaf::SourceDeckPredicate {
        name: "phase/07".to_owned(),
        actual_deck: actual.clone(),
        expected_deck: expected.clone(),
        required_claims: required.clone(),
        present_claims: present.clone(),
    };
    assert_eq!(stored, &super::digest_of(&leaf, true, DECK_DETAIL).unwrap());
    assert!(view.contains(&hex_field(&actual)));
    assert!(view.contains(&hex_field(&expected)));
    let required_text = required.into_iter().collect::<Vec<_>>().join("\n");
    let present_text = present.into_iter().collect::<Vec<_>>().join("\n");
    assert!(view.contains(&hex_field(&required_text)));
    assert!(view.contains(&hex_field(&present_text)));
    assert!(view.contains(&hex_field(DECK_DETAIL)));
    assert!(view.contains("pass phase/07 "));
    assert!(view.contains("pass phase/02 "));
    assert!(view.contains("pass phase/03 "));
    assert!(view.contains("pass phase/11 "));
    assert!(view.contains("pass phase/12 "));
    assert!(view.contains("pass phase/10 "));
    assert!(
        view.contains("pass phase/14 "),
        "{}",
        super::compare::last_deck()
    );
}
