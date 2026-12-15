// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 3 binding for terminal checkout custody.
//!
//! The expected line is the first land observation's postimage with write
//! count 0 and reason `already-landed`. The retained line is the second
//! observation. The first observation must have written once. A missing
//! pair or a different byte leaves claim 3 unproved and does not change
//! claims 1 or 2.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::custody_claim;

/// Claim admissions after claim 3 has been considered.
///
/// Earlier admissions stay in order. Claim 3 is appended only when the
/// land pair is the terminal custody observation.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Ok(bound) = custody_claim::admit(occurrence, bundle) else {
        return (admissions, checks);
    };
    let checker = bound.admission.checker.clone();
    checks
        .revocations
        .insert(checker.clone(), RevocationStatus::Current);
    checks.owners.insert(checker, bound.checks.catalog);
    admissions.push(bound.admission);
    (admissions, checks)
}

#[cfg(test)]
fn custody_lines(bundle: &Datum) -> Option<(String, String)> {
    custody_claim::custody_lines(bundle)
}

#[cfg(test)]
mod tests {
    use super::{custody_lines, extend};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};

    const HASH: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
    const HEAD: &str = "e178aeacff702e626af81f3e92f9bd7facd17b2a";

    #[test]
    fn a_terminal_land_pair_admits_claim_3() {
        let bundle = bundle(0, HASH, HEAD);
        let (retained, expected) = custody_lines(&bundle).expect("pair");
        assert_eq!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 3);
    }

    #[test]
    fn a_second_write_admits_nothing() {
        let bundle = bundle(1, HASH, HEAD);
        let (retained, expected) = custody_lines(&bundle).expect("pair");
        assert_ne!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_changed_second_postimage_does_not_match() {
        let (retained, expected) = custody_lines(&bundle(
            0,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            HEAD,
        ))
        .expect("pair");
        assert_ne!(retained, expected);
    }

    #[test]
    fn matching_bytes_on_different_heads_leave_custody_open() {
        let other_head = "36e36bab155808d7109a61ce4711c5622617cca8";
        let pair = bundle(0, HASH, other_head);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &pair,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    fn bundle(second_writes: u64, second_hash: &str, second_head: &str) -> sim_kernel::Datum {
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{HASH}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{second_head}\") (postimage-sha256 \"{second_hash}\") (reason \"already-landed\") (writes {second_writes}))
"
        );
        native_bundle_from_log(&log).expect("bundle")
    }
}
