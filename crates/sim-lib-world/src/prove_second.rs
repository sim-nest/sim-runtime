// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 7 binding for the zero-work second pass.
//!
//! The expected line is the compiled second-pass law. The retained line
//! is the first deliver realization and noop, plus the second converge
//! and the second deliver. The first converge case must be one of the
//! sealed cases and its invoke count must be non-zero; those facts are
//! not copied into the expected line. The converge vector and the
//! deliver vector must each hold exactly two records, and both positions
//! must be the real tag. A gap or a third record leaves claim 7
//! unproved. A law match without each rendered row in this occurrence's
//! retained succession also leaves claim 7 unproved. A stage observation
//! does not admit claim 7. This module does not admit claims 8 through 25.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::second_claim;

/// Claim admissions after claim 7 has been considered.
///
/// Earlier admissions stay in order. Claim 7 is appended only when the
/// second pass matches the compiled law and the retained succession
/// contains each rendered row.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Ok(bound) = second_claim::admit(occurrence, bundle) else {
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
fn scope_lines(bundle: &Datum) -> Option<(String, String)> {
    second_claim::scope_lines(bundle)
}

#[cfg(test)]
mod tests {
    use super::{extend, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::stage_one;
    use sim_kernel::Datum;

    #[test]
    fn a_second_pass_matches_the_law_without_the_succession() {
        let bundle = bundle("preserve", 5, 0, "native", false);
        let (retained, expected) = scope_lines(&bundle).expect("pass");
        assert_eq!(retained, expected);
        assert!(!expected.contains("stage-one"), "{expected}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_second_invoke_admits_nothing() {
        let bundle = bundle("preserve", 5, 1, "native", false);
        let (retained, expected) = scope_lines(&bundle).expect("pass");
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
    fn a_native_first_case_admits_nothing() {
        let bundle = bundle("native", 5, 0, "native", false);
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_third_converge_admits_nothing() {
        let mut log = pass_log("preserve", 5, 0, "native", false);
        log.push_str("#(world/converge-v1 (case \"native\") (effects 0) (invokes 0))\n");
        let bundle = native_bundle_from_log(&log).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_gap_then_a_third_converge_admits_nothing() {
        let log = "\
WORLD_VERSION 0.1.37
#(world/converge-v1 (case \"preserve\") (effects 0) (invokes 5))
#(world/converge-gap-v1 (case \"native\") (effects 0) (evidence \"dropped\") (reason \"native-uncommitted\") (resident true) (subprocesses 0))
#(world/converge-v1 (case \"native\") (effects 0) (invokes 0))
#(world/deliver-v1 (effects 0) (noop false) (realization \"native\"))
#(world/deliver-v1 (effects 0) (noop true) (realization \"native\"))
";
        let bundle = native_bundle_from_log(log).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_deliver_gap_before_the_second_pass_admits_nothing() {
        let log = "\
WORLD_VERSION 0.1.37
#(world/converge-v1 (case \"preserve\") (effects 0) (invokes 5))
#(world/converge-v1 (case \"native\") (effects 0) (invokes 0))
#(world/deliver-gap-v1 (effects 0) (realization \"native\") (reason \"catalog-unseen\") (resident true) (selector \"native-fixed\") (subprocesses 0))
#(world/deliver-v1 (effects 0) (noop true) (realization \"native\"))
";
        let bundle = native_bundle_from_log(log).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_delivery_without_converge_admits_nothing() {
        let log = "\
WORLD_VERSION 0.1.37
#(world/deliver-v1 (effects 0) (noop false) (realization \"native\"))
#(world/deliver-v1 (effects 0) (noop true) (realization \"native\"))
";
        let bundle = native_bundle_from_log(log).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
    }

    fn bundle(
        first_case: &str,
        first_invokes: u64,
        second_invokes: u64,
        first_realization: &str,
        first_noop: bool,
    ) -> Datum {
        native_bundle_from_log(&pass_log(
            first_case,
            first_invokes,
            second_invokes,
            first_realization,
            first_noop,
        ))
        .expect("bundle")
    }

    fn pass_log(
        first_case: &str,
        first_invokes: u64,
        second_invokes: u64,
        first_realization: &str,
        first_noop: bool,
    ) -> String {
        format!(
            "\
WORLD_VERSION 0.1.37
#(world/converge-v1 (case \"{first_case}\") (effects 0) (invokes {first_invokes}))
#(world/converge-v1 (case \"native\") (effects 0) (invokes {second_invokes}))
#(world/deliver-v1 (effects 0) (noop {first_noop}) (realization \"{first_realization}\"))
#(world/deliver-v1 (effects 0) (noop true) (realization \"native\"))
"
        )
    }

    #[test]
    fn a_second_pass_clears_claim_7_and_leaves_claim_9() {
        let carried = with_owner(&owner_log());
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 3 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 4 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 5 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 6 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 7 claim-unproved"), "{missing}");
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(missing.contains("claim 9 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    fn with_owner(log: &str) -> Datum {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        let document = format!("sim-world-completion-evidence-v1\nsuccession\n{log}.\nedge 1 2\n");
        let before = complete(&document);
        assert_eq!(field(&before, "missing"), "claim 8 support-missing");
        let occurrence = field(&before, "occurrence");
        record_owner(&occurrence);
        let after = complete(&document);
        assert_eq!(field(&after, "occurrence"), occurrence);
        assert_eq!(field(&after, "domain"), "");
        let _ = std::fs::remove_dir_all(root);
        after
    }

    fn record_owner(occurrence: &str) {
        stage_one::execute_for(occurrence).expect("stage owner");
        stage_one::copied_prediction_is_refused("affected conclusion/01").expect("copied");
        stage_one::same_role_is_refused().expect("roles");
        stage_one::unreviewed_freeze_is_refused().expect("freeze");
        stage_one::short_bound_is_refused(10_000, 9_499, 7_000).expect("short");
        stage_one::swapped_set_is_refused().expect("swapped");
        crate::cold_stage::execute_for(occurrence).expect("cold owner");
        crate::cold_stage::scripted_receipt_is_refused("conclusion/01").expect("scripted");
        crate::cold_stage::contradictory_basis_is_false_reuse().expect("basis");
    }

    struct ClearRoot;

    impl Drop for ClearRoot {
        fn drop(&mut self) {
            stage_one::set_stage_observation_root(None);
        }
    }

    fn complete(document: &str) -> Datum {
        super::super::ProveCommandLib::new()
            .run(&["prove", "complete", document].map(str::to_owned))
            .expect("complete")
    }

    fn field(value: &Datum, name: &str) -> String {
        let Datum::Node { tag, fields } = value else {
            panic!("not a node");
        };
        assert_eq!(tag.as_qualified_str(), "world/completion-return-v1");
        for (field, inner) in fields {
            if field.to_string() == name {
                let Datum::String(text) = inner else {
                    panic!("{name} is not text");
                };
                return text.clone();
            }
        }
        panic!("missing {name}");
    }

    fn quoted(record: &str, name: &str) -> String {
        let key = format!("({name} \"");
        let start = record.find(&key).expect(name) + key.len();
        let end = record[start..].find('"').expect("close");
        record[start..start + end].to_owned()
    }

    fn owner_log() -> String {
        let version = env!("CARGO_PKG_VERSION");
        let rows = super::super::prove_closure::export_rows().expect("closure rows");
        let export = format!(
            "\
export world/succession-export-v1
package sim-lib-world {version} registry
linux native
project bramble
input provider/widget observed widget-body
{rows}"
        );
        let record = crate::succeed::run(
            &export,
            "pin-release-commit bramble provider/shade observed shade-next",
        )
        .expect("succession");
        let succession = crate::command::render(&record);
        let id = quoted(&succession, "change-id");
        let project = quoted(&succession, "project");
        let change = quoted(&succession, "change");
        let head = "e178aeacff702e626af81f3e92f9bd7facd17b2a";
        let hash = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
        format!(
            "\
WORLD_VERSION {version}
#(world/converge-v1 (case \"preserve\") (effects 0) (invokes 5) (resident true) (subprocesses 0))
#(world/converge-v1 (case \"native\") (effects 0) (invokes 0) (resident true) (subprocesses 0))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"already-landed\") (writes 0))
{succession}
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
#(world/deliver-v1 (change \"{id}\") (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (publication \"deliver/native/{id}\") (realization \"native\") (resident true) (subprocesses 0))
#(world/protected-use-v1 (change \"{change}\") (grant \"issuer/product-purpose\") (installed-use \"world/product-use-v1\") (issuer \"issuer/private-component\") (producer \"performer/protected-producer\") (project \"{project}\") (purpose \"world/product-use-v1\") (shape \"world/config-v1\"))
"
        )
    }
}
