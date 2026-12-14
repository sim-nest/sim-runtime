// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Artifact postimage taken from the land command's second file read.
//!
//! The land command opens the checkout file again and can store that
//! hash beside the custody hash. A completion document that repeats
//! those two strings did not perform the open, so this list stays empty.

use sim_kernel::Datum;

use super::ArtifactPostimage;

/// Submitted land rows do not supply an artifact.
///
/// Equal `observed-sha256` and `postimage-sha256` strings are the
/// document repeating itself. They are not the land command's second open.
pub(crate) fn land_artifacts(bundle: &Datum) -> Vec<ArtifactPostimage> {
    let _submitted = bundle;
    Vec::new()
}

#[cfg(test)]
mod tests {
    use sim_kernel::Symbol;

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
    fn copied_hashes_supply_no_artifact() {
        let fresh = bundle(vec![
            row("abc", Some(HASH), HASH),
            row("abc", Some(HASH), HASH),
        ]);
        assert!(
            land_artifacts(&fresh).is_empty(),
            "copied hashes became an artifact"
        );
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
