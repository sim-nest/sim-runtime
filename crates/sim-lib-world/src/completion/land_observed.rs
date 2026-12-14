// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Artifact postimage taken from the land command's second file read.
//!
//! `postimage-sha256` is the custody read-back. `observed-sha256` is a
//! later open of the same checkout file. The artifact list carries the
//! observed hash only when both land rows store both fields and every
//! one of those four strings is the same non-empty lowercase hash. A row
//! that has only the custody hash supplies nothing.

use sim_kernel::{Datum, Symbol};

use super::ArtifactPostimage;

/// Observed checkout hash, when both land rows record the same pair.
pub(crate) fn land_artifacts(bundle: &Datum) -> Vec<ArtifactPostimage> {
    let Some(rows) = rows(bundle) else {
        return Vec::new();
    };
    let first = rows[0];
    let second = rows[1];
    let Some(owner) = same_text(first, second, "head") else {
        return Vec::new();
    };
    let Some(postimage) = same_hash(first, second) else {
        return Vec::new();
    };
    vec![ArtifactPostimage { owner, postimage }]
}

fn rows(bundle: &Datum) -> Option<Vec<&[(Symbol, Datum)]>> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let Datum::Vector(records) = field(fields, "land")? else {
        return None;
    };
    let mut rows = Vec::new();
    for record in records {
        rows.push(node_fields(record, "world/land-checkout-v1")?);
    }
    if rows.len() == 2 { Some(rows) } else { None }
}

fn same_hash(first: &[(Symbol, Datum)], second: &[(Symbol, Datum)]) -> Option<String> {
    let mut hashes = Vec::new();
    for row in [first, second] {
        for name in ["observed-sha256", "postimage-sha256"] {
            hashes.push(hash_field(row, name)?);
        }
    }
    let observed = hashes[0].clone();
    if hashes.iter().all(|hash| hash == &observed) {
        Some(observed)
    } else {
        None
    }
}

fn same_text(first: &[(Symbol, Datum)], second: &[(Symbol, Datum)], name: &str) -> Option<String> {
    let left = string_field(first, name)?;
    let right = string_field(second, name)?;
    if left == right { Some(left) } else { None }
}

fn hash_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    let value = string_field(fields, name)?;
    if value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Some(value)
    } else {
        None
    }
}

fn string_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name) {
        Some(Datum::String(value)) if !value.trim().is_empty() => Some(value.clone()),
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

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
    const OTHER: &str = "a38b4b687a3fe7577f2b684859c250bf8862e3580fd43e8df2ee97b49a4f0cb6";

    fn row(head: &str, observed: Option<&str>, postimage: &str) -> Datum {
        let mut fields = vec![
            (Symbol::new("head"), Datum::String(head.to_owned())),
            (
                Symbol::new("postimage-sha256"),
                Datum::String(postimage.to_owned()),
            ),
        ];
        if let Some(observed) = observed {
            fields.push((
                Symbol::new("observed-sha256"),
                Datum::String(observed.to_owned()),
            ));
        }
        Datum::Node {
            tag: Symbol::qualified("world", "land-checkout-v1"),
            fields,
        }
    }

    fn bundle(rows: Vec<Datum>) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(Symbol::new("land"), Datum::Vector(rows))],
        }
    }

    #[test]
    fn a_custody_hash_alone_supplies_no_artifact() {
        let fresh = bundle(vec![row("head", None, HASH), row("head", None, HASH)]);
        assert!(land_artifacts(&fresh).is_empty());
    }

    #[test]
    fn agreeing_reads_keep_the_observed_hash() {
        let fresh = bundle(vec![
            row("abc", Some(HASH), HASH),
            row("abc", Some(HASH), HASH),
        ]);
        let found = land_artifacts(&fresh);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].owner, "abc");
        assert_eq!(found[0].postimage, HASH);
    }

    #[test]
    fn a_mismatch_or_a_single_row_supplies_nothing() {
        let split = bundle(vec![
            row("abc", Some(HASH), HASH),
            row("abc", Some(OTHER), OTHER),
        ]);
        assert!(land_artifacts(&split).is_empty());
        let copied = bundle(vec![
            row("abc", Some(HASH), OTHER),
            row("abc", Some(HASH), OTHER),
        ]);
        assert!(land_artifacts(&copied).is_empty());
        let one = bundle(vec![row("abc", Some(HASH), HASH)]);
        assert!(land_artifacts(&one).is_empty());
    }
}
