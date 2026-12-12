// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 8 stage line the completion owner admits.
//!
//! The line is the reviewed assay text plus the occurrence that assay
//! bound. A diagnostic line is not this assay. The stage owner retains
//! the line for that occurrence. The completion command reads the retained
//! line. A line the completion caller writes is not this record.

/// Reviewed stage-one assay text, without the occurrence suffix.
pub const ASSAY: &str = concat!(
    "oracle-reviewed denominator-40 bounds-100-95-70 ",
    "copied-refused roles-refused freeze-refused short-refused swapped-refused"
);

/// Stage line stored for one occurrence.
#[must_use]
pub fn line(occurrence: &str) -> String {
    format!("{ASSAY} occurrence {occurrence}")
}

/// Reports whether `line` is the assay for some occurrence token.
#[must_use]
pub fn admitted_line(line: &str) -> bool {
    occurrence_of(line).is_some()
}

/// Reports whether `line` is the assay bound to `occurrence`.
#[must_use]
pub fn admitted_for(line: &str, occurrence: &str) -> bool {
    occurrence_of(line) == Some(occurrence)
}

/// Occurrence token at the end of an admitted stage line.
#[must_use]
pub fn occurrence_of(line: &str) -> Option<&str> {
    let rest = line.strip_prefix(ASSAY)?;
    let occurrence = rest.strip_prefix(" occurrence ")?;
    is_token(occurrence).then_some(occurrence)
}

/// The stage owner retains `line` as the claim 8 record for `occurrence`.
pub fn retain(occurrence: &str, line: &str) {
    holds()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(occurrence.to_owned(), line.to_owned());
}

/// The claim 8 line the stage owner retained for `occurrence`.
#[must_use]
pub fn retained(occurrence: &str) -> Option<String> {
    holds()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(occurrence)
        .cloned()
}

/// Drops the retained claim 8 line for `occurrence`.
pub fn forget(occurrence: &str) {
    holds()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .remove(occurrence);
}

fn holds() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
    static HOLDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, String>>> =
        std::sync::OnceLock::new();
    HOLDS.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Reports whether `value` can be a selected occurrence.
#[must_use]
pub fn is_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && !value.contains("completion/claim-")
        && value
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b' ')
}
