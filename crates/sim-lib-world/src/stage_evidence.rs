// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 8 stage line the completion owner admits.
//!
//! The line is the reviewed assay text plus the occurrence that assay
//! bound. A diagnostic line is not this assay. The stage owner records the
//! bond for that occurrence. The completion command admits this line only
//! when that bond is recorded. A line the completion caller writes is not
//! this record.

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
