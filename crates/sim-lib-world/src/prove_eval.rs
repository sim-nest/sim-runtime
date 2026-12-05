// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Evaluation of one sealed proof program over projected fact text.
//!
//! The known programs bind a canonical image. Any other program still runs,
//! and its text is part of the result.

/// Program for a leaf whose facts name neither proof code nor checker code.
pub const PURE: &str = "pure-check semantic text is canonical and non-empty";
/// Program for a leaf that names the proof-code fact.
pub const PROOF_ALPHA: &str = "pure-check proof-code-alpha binds the projected bytes";
/// Program for a leaf that names the checker fact.
pub const CHECKER_ALPHA: &str = "pure-check checker-alpha binds the projected bytes";

/// Proof-code text implied by sealed dependency names.
pub fn code_for<'a>(facts: impl IntoIterator<Item = &'a str>) -> &'static str {
    let mut proof = false;
    let mut checker = false;
    for fact in facts {
        if fact == "change/proof-code-alpha" {
            proof = true;
        } else if fact == "change/checker-alpha" {
            checker = true;
        }
    }
    if proof {
        PROOF_ALPHA
    } else if checker {
        CHECKER_ALPHA
    } else {
        PURE
    }
}

/// Canonical image of one raw fact, independent of the semantic-text provider.
pub fn independent_canonical(raw: &str) -> String {
    let mut lines = raw
        .split('\n')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    lines.sort_unstable();
    lines.join("\n")
}

/// Encodes projected texts so a proof program can recover each string.
pub fn frame_texts(texts: &[String]) -> String {
    let mut out = format!("{}\n", texts.len());
    for text in texts {
        out.push_str(&format!("{}\n", text.len()));
        out.push_str(text);
    }
    out
}

/// Reads two framed text lists from one body.
pub fn split_text_lists(body: &str) -> Option<(Vec<String>, Vec<String>)> {
    let (projected, rest) = take_list(body)?;
    let (canonical, rest) = take_list(rest)?;
    rest.is_empty().then_some((projected, canonical))
}

fn take_list(input: &str) -> Option<(Vec<String>, &str)> {
    let (count_line, rest) = input.split_once('\n')?;
    let count: usize = count_line.parse().ok()?;
    let mut rest = rest;
    let mut texts = Vec::with_capacity(count);
    for _ in 0..count {
        let (len_line, after) = rest.split_once('\n')?;
        let len: usize = len_line.parse().ok()?;
        if after.len() < len {
            return None;
        }
        let (text, after) = after.split_at(len);
        texts.push(text.to_owned());
        rest = after;
    }
    Some((texts, rest))
}

/// Runs the short program. The known programs bind a canonical image. Any
/// other program still runs, and its text is part of the result.
pub fn evaluate(program: &str, texts: &[String]) -> String {
    let image = texts
        .iter()
        .map(|text| independent_canonical(text))
        .collect::<Vec<_>>()
        .join("\n");
    match program {
        PURE => format!("canonical nonempty\n{image}"),
        PROOF_ALPHA => format!("alpha binds\n{image}"),
        CHECKER_ALPHA => format!("checker binds\n{image}"),
        other => format!("changed program\n{other}\n{image}"),
    }
}
