// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Release obligations taken from the install command's checksum pair.
//!
//! `recorded-sha256` is the installer file. `observed-sha256` is a later
//! hash of the `.crate` bytes. The obligation carries that hash only when
//! both rows store both fields, every one of those four strings is the
//! same lowercase digest, and the package is the crate this binary was
//! built as. A digest of the compiled package line is not that checksum.
//! A begin word is not an input. One row, a mismatch, or another package
//! supplies nothing.

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use super::ReleaseObligation;

struct Row {
    name: String,
    version: String,
    recorded: String,
    observed: String,
}

/// Installed checksum, when both release rows record the same pair.
pub(crate) fn installed_releases(log: &str) -> Vec<ReleaseObligation> {
    let mut rows = Vec::new();
    for line in log.lines() {
        let line = line.trim();
        if !line.starts_with("#(world/release-install-v1 ") && line != "#(world/release-install-v1)"
        {
            continue;
        }
        let Some(datum) = crate::deliver::parse_datum(line) else {
            return Vec::new();
        };
        let Some(row) = row_from(&datum) else {
            return Vec::new();
        };
        rows.push(row);
    }
    if rows.len() != 2 {
        return Vec::new();
    }
    let first = &rows[0];
    let second = &rows[1];
    if first.name != second.name
        || first.version != second.version
        || first.recorded != first.observed
        || first.recorded != second.recorded
        || first.recorded != second.observed
        || first.name != env!("CARGO_PKG_NAME")
        || first.version != env!("CARGO_PKG_VERSION")
        || first.recorded == package_line_digest()
    {
        return Vec::new();
    }
    vec![ReleaseObligation {
        name: first.name.clone(),
        registry_published: true,
        source_release: first.recorded.clone(),
        version: first.version.clone(),
        order: 0,
    }]
}

fn row_from(datum: &Datum) -> Option<Row> {
    let fields = node_fields(datum, "world/release-install-v1")?;
    Some(Row {
        name: text(fields, "name")?,
        version: text(fields, "version")?,
        recorded: hash_field(fields, "recorded-sha256")?,
        observed: hash_field(fields, "observed-sha256")?,
    })
}

fn package_line_digest() -> String {
    sha256(crate::evidence::release_claim::compiled_package_line().as_bytes())
}

fn sha256(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn hash_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    let text = text(fields, name)?;
    if text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Some(text)
    } else {
        None
    }
}

fn text(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        let Datum::String(text) = value else {
            return None;
        };
        if found.replace(text.clone()).is_some() {
            return None;
        }
    }
    found
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use sim_kernel::{Datum, Symbol};

    use super::installed_releases;
    use super::package_line_digest;
    use crate::command_steps::render;

    fn row(name: &str, version: &str, recorded: &str, observed: &str) -> String {
        let datum = Datum::Node {
            tag: Symbol::qualified("world", "release-install-v1"),
            fields: vec![
                (Symbol::new("name"), Datum::String(name.to_owned())),
                (
                    Symbol::new("observed-sha256"),
                    Datum::String(observed.to_owned()),
                ),
                (
                    Symbol::new("recorded-sha256"),
                    Datum::String(recorded.to_owned()),
                ),
                (Symbol::new("version"), Datum::String(version.to_owned())),
            ],
        };
        render(&datum)
    }

    #[test]
    fn a_package_line_or_one_row_supplies_nothing() {
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_ne!(hash, package_line_digest());
        let one = row("sim-lib-world", "0.1.37", hash, hash);
        assert!(installed_releases(&one).is_empty());
        let line = package_line_digest();
        let copied = format!(
            "{}\n{}\n",
            row("sim-lib-world", "0.1.37", &line, &line),
            row("sim-lib-world", "0.1.37", &line, &line)
        );
        assert!(installed_releases(&copied).is_empty());
        let begin = "#(world/succession-v1 (begin \"package sim-lib-world 0.1.37 registry\") (origin \"registry\"))";
        assert!(installed_releases(begin).is_empty());
    }

    #[test]
    fn a_mismatch_supplies_nothing() {
        let left = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let right = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        let log = format!(
            "{}\n{}\n",
            row("sim-lib-world", "0.1.37", left, left),
            row("sim-lib-world", "0.1.37", right, right)
        );
        assert!(installed_releases(&log).is_empty());
        let split = format!(
            "{}\n{}\n",
            row("sim-lib-world", "0.1.37", left, right),
            row("sim-lib-world", "0.1.37", left, right)
        );
        assert!(installed_releases(&split).is_empty());
    }
}
