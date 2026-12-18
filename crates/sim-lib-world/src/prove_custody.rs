// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 3 binding for terminal checkout custody.
//!
//! The expected line is the first land observation's postimage with write
//! count 0 and reason `already-landed`. The retained line is the second
//! observation. The first observation must have written once. Both heads
//! must be reads the land owner retained for this occurrence. A missing
//! pair, a missing read, or a different byte leaves claim 3 unproved and
//! does not change claims 1 or 2.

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
fn custody_lines(occurrence: &str, bundle: &Datum) -> Option<(String, String)> {
    custody_claim::custody_lines(occurrence, bundle)
}

#[cfg(test)]
mod tests {
    use super::{custody_lines, extend};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};

    const HASH: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
    const HEAD: &str = "e178aeacff702e626af81f3e92f9bd7facd17b2a";

    #[test]
    fn a_submitted_land_pair_without_a_retained_read_admits_nothing() {
        let bundle = bundle(0, HASH, HEAD);
        assert!(custody_lines("occurrence-test", &bundle).is_none());
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_retained_terminal_pair_admits_claim_3() {
        let (_root, occurrence) = retain(&[(HEAD, HASH)]);
        let bundle = bundle(0, HASH, HEAD);
        let (retained, expected) = custody_lines(&occurrence, &bundle).expect("pair");
        assert_eq!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            &occurrence,
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 3);
    }

    #[test]
    fn a_second_write_with_a_retained_read_admits_nothing() {
        let (_root, occurrence) = retain(&[(HEAD, HASH)]);
        let bundle = bundle(1, HASH, HEAD);
        let (retained, expected) = custody_lines(&occurrence, &bundle).expect("pair");
        assert_ne!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            &occurrence,
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_changed_second_postimage_is_not_the_retained_read() {
        let (_root, occurrence) = retain(&[(HEAD, HASH)]);
        let other = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(custody_lines(&occurrence, &bundle(0, other, HEAD)).is_none());
    }

    #[test]
    fn matching_bytes_on_different_heads_leave_custody_open() {
        let other_head = "36e36bab155808d7109a61ce4711c5622617cca8";
        let (_root, occurrence) = retain(&[(HEAD, HASH), (other_head, HASH)]);
        let pair = bundle(0, HASH, other_head);
        let (retained, expected) = custody_lines(&occurrence, &pair).expect("pair");
        assert_ne!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &pair,
            &occurrence,
        );
        assert!(admissions.is_empty());
    }

    fn retain(reads: &[(&str, &str)]) -> (ClearRoot, String) {
        let root = crate::converge::native_store::private_hold_dir();
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        assert!(crate::stage_one::begin_succession(), "succession open");
        crate::stage_one::publish_succession(&succession_row()).expect("succession");
        let log = crate::stage_one::read_succession().expect("log");
        for (head, postimage) in reads {
            crate::completion::retain_land_read(head, postimage, Some(&log));
        }
        let occurrence = crate::succeed::occurrence_of(&log);
        (ClearRoot(root), occurrence)
    }

    fn succession_row() -> sim_kernel::Datum {
        sim_kernel::Datum::Node {
            tag: sim_kernel::Symbol::qualified("world", "succession-v1"),
            fields: Vec::new(),
        }
    }

    struct ClearRoot(std::path::PathBuf);

    impl Drop for ClearRoot {
        fn drop(&mut self) {
            crate::stage_one::set_stage_observation_root(None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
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
