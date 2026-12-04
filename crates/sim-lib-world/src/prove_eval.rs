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
