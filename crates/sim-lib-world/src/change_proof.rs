// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim-25 tokens for one selected occurrence.
//!
//! The frontier token is the content id of `prove/frontier/` plus the
//! subject the stage owner recorded. The checker token is the content id
//! of that record's author and reviewer. The original token is the SHA-256
//! of the succession begin. The law uses the compiled subject, author, and
//! reviewer, and the same begin only when its package line is the compiled
//! package line. A stage line in the log is not the recorded proof. This
//! module does not write a proof file and does not clear `claim 20
//! support-9` or `claim 21 support-10`.

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use super::review_claim;
use super::subject_claim;
use super::{compiled_package_line, retained_package_line};

/// Law text for the bundle's begin, or nothing when that begin is refused.
pub(crate) fn law_text(bundle: &Datum) -> Option<String> {
    let begin = agreed_begin(bundle)?;
    let (author, reviewer) = compiled_review()?;
    let subject = subject_claim::law_line()?;
    let subject = subject.strip_prefix("subject ")?;
    render_tokens(subject, &author, &reviewer, &begin)
}

/// Tokens from the stage proof recorded for `occurrence`.
///
/// A missing proof, a log row, or a begin that is not the compiled package
/// line returns nothing.
pub(crate) fn observed_text(bundle: &Datum, occurrence: &str) -> Option<String> {
    let proof = crate::completion::NativeStageProof::recorded_for(occurrence)?;
    let stage = &proof.stage_one.stage;
    if stage.occurrence != occurrence {
        return None;
    }
    let begin = agreed_begin(bundle)?;
    render_tokens(&stage.subject, &stage.author, &stage.reviewer, &begin)
}

/// Frontier, checker, and original for one subject and one begin.
pub(crate) fn render_tokens(
    subject: impl AsRef<str>,
    author: impl AsRef<str>,
    reviewer: impl AsRef<str>,
    begin: impl AsRef<str>,
) -> Option<String> {
    let subject = subject.as_ref();
    let author = author.as_ref();
    let reviewer = reviewer.as_ref();
    let begin = begin.as_ref();
    if retained_package_line(begin)? != compiled_package_line() {
        return None;
    }
    let subject = plain(subject)?;
    let author = plain(author)?;
    let reviewer = plain(reviewer)?;
    let checker = format!("author {author}\nreviewer {reviewer}");
    Some(format!(
        "frontier {frontier}\nchecker {checker}\noriginal {original}",
        frontier = token(&format!("prove/frontier/{subject}"))?,
        checker = token(&checker)?,
        original = sha256_hex(begin.as_bytes()),
    ))
}

fn compiled_review() -> Option<(String, String)> {
    let law = review_claim::law_line();
    let mut lines = law.lines();
    let author = lines.next()?.strip_prefix("author ")?.to_owned();
    let reviewer = lines.next()?.strip_prefix("reviewer ")?.to_owned();
    lines.next().is_none().then_some((author, reviewer))
}

fn agreed_begin(bundle: &Datum) -> Option<String> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let Datum::Vector(records) = field(fields, "succession")? else {
        return None;
    };
    let mut begin = None;
    let mut saw = false;
    for record in records {
        let Some(row) = node_fields(record, "world/succession-v1") else {
            continue;
        };
        saw = true;
        let text = string_field(row, "begin")?;
        if text.is_empty() || text.contains('\r') {
            return None;
        }
        if begin.as_ref().is_some_and(|kept| kept != &text) {
            return None;
        }
        begin = Some(text);
    }
    if saw { begin } else { None }
}

fn plain(token: &str) -> Option<&str> {
    (!token.is_empty()
        && token
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b';'))
    .then_some(token)
}

fn token(body: &str) -> Option<String> {
    let id = crate::provider::content_id(Datum::String(body.to_owned())).ok()?;
    Some(hex(&id.bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

fn string_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name)? {
        Datum::String(value) => Some(value.clone()),
        _ => None,
    }
}

fn field<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Option<&'a Datum> {
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(value);
    }
    found
}
