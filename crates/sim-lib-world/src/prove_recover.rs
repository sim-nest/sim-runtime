// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 9 binding for the recovery pair.
//!
//! The expected line is the compiled recovery law. The retained line is
//! the first recover record's effect count and the second recover
//! record's case, invoke count, and effect count. The first case must be
//! one of the sealed recovery cases and its invoke count must be
//! non-zero. Those facts are not copied into the expected line. The
//! recover vector must hold exactly two records, and both positions must
//! be `world/recover-v1`. A gap or a third record leaves claim 9
//! unproved. A law match without each rendered row in this occurrence's
//! retained succession also leaves claim 9 unproved. The same submitted
//! pair clears claim 9 when the retained succession is this occurrence
//! and contains each rendered row. An absent succession, or a succession
//! from another occurrence, leaves that gap. This module does
//! not read the second-pass line, the stage observation, the
//! protected-use line, the delivery line, the land pair, the closure,
//! or the package line. It does not admit claims 10 through 25.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::recover_claim;

/// Claim admissions after claim 9 has been considered.
///
/// Earlier admissions stay in order. Claim 9 is appended only when the
/// recovery pair matches the compiled law and the retained succession
/// contains each rendered row.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Ok(bound) = recover_claim::admit(occurrence, bundle) else {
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
    recover_claim::scope_lines(bundle)
}

#[cfg(test)]
mod tests {
    use super::{extend, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::stage_one;
    use sim_kernel::Datum;

    #[test]
    fn a_recover_pair_matches_the_law_without_the_succession() {
        let bundle = bundle("stop", 8, 0, 0, 0);
        let (retained, expected) = scope_lines(&bundle).expect("recover");
        assert_eq!(retained, expected);
        assert!(!expected.contains("second-pass"), "{expected}");
        assert!(!expected.contains("stop"), "{expected}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_other_law_case_matches_the_law_without_the_succession() {
        let bundle = bundle("admit", 4, 0, 0, 0);
        let (retained, expected) = scope_lines(&bundle).expect("recover");
        assert_eq!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_detail_is_not_the_recovery_line() {
        let first = record("stop", 8, 0, "held");
        let second = record("native", 0, 0, "other-detail");
        let log = format!("WORLD_VERSION 0.1.37\n{first}{second}");
        let bundle = native_bundle_from_log(&log).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("recover");
        assert_eq!(retained, expected);
        assert!(!retained.contains("other-detail"), "{retained}");
    }

    #[test]
    fn a_second_recover_invoke_admits_nothing() {
        let bundle = bundle("stop", 8, 1, 0, 0);
        let (retained, expected) = scope_lines(&bundle).expect("recover");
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
    fn a_first_effects_byte_admits_nothing() {
        let bundle = bundle("stop", 8, 0, 1, 0);
        let (retained, expected) = scope_lines(&bundle).expect("recover");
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
    fn a_native_first_recover_admits_nothing() {
        let bundle = bundle("native", 8, 0, 0, 0);
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_zero_first_invoke_admits_nothing() {
        let bundle = bundle("stop", 0, 0, 0, 0);
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_swapped_recover_pair_admits_nothing() {
        let first = record("native", 0, 0, "fixed");
        let second = record("stop", 8, 0, "held");
        let log = format!("WORLD_VERSION 0.1.37\n{first}{second}");
        let bundle = native_bundle_from_log(&log).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_second_case_stop_admits_nothing() {
        let first = record("stop", 8, 0, "held");
        let second = record("stop", 0, 0, "fixed");
        let log = format!("WORLD_VERSION 0.1.37\n{first}{second}");
        let bundle = native_bundle_from_log(&log).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("recover");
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
    fn a_gap_then_a_third_recover_admits_nothing() {
        let log = "\
WORLD_VERSION 0.1.37
#(world/recover-v1 (case \"stop\") (effects 0) (invokes 8))
#(world/recover-gap-v1 (case \"native\") (effects 0) (evidence \"dropped\") (reason \"native-uncommitted\") (resident true) (subprocesses 0))
#(world/recover-v1 (case \"native\") (effects 0) (invokes 0))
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
    fn a_second_pass_without_recover_admits_nothing() {
        let log = "\
WORLD_VERSION 0.1.37
#(world/converge-v1 (case \"preserve\") (effects 0) (invokes 5))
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
    fn a_recover_pair_without_the_succession_record_leaves_claim_9_unproved() {
        let carried = with_owner(&owner_log());
        let missing = field(&carried, "missing");
        crate::prove_command::assert_claim_gaps(&missing, 2..=9, &[3, 4, 5, 7, 9]);
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(missing.contains("claim 9 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 10 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 15 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
        println!("CLAIM9_ABSENT_RECEIPT claim 9 claim-unproved");
    }

    #[test]
    fn a_matching_recover_succession_clears_claim_9() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        let submitted = owner_log();
        let retained = publish_rows(&submitted);
        assert_eq!(retained, submitted);
        let occurrence = crate::succeed::occurrence_of(&retained);
        let document = document_for(&retained);
        let before = complete(&document);
        assert_eq!(field(&before, "missing"), "claim 8 support-missing");
        assert_eq!(field(&before, "occurrence"), occurrence);
        record_owner(&occurrence);
        assert_eq!(
            stage_one::read_succession().as_deref(),
            Some(retained.as_str()),
            "stage evidence replaced the succession"
        );

        let matching = complete(&document);
        let matching_missing = field(&matching, "missing");
        assert!(
            !matching_missing.contains("claim 9 claim-unproved"),
            "{matching_missing}"
        );
        assert_eq!(field(&matching, "occurrence"), occurrence);
        assert_eq!(field(&matching, "domain"), "");
        println!("CLAIM9_MATCHING cleared");

        std::fs::remove_file(root.join("succession-record")).expect("remove succession");
        assert!(stage_one::read_succession().is_none());
        let absent = complete(&document);
        let absent_missing = field(&absent, "missing");
        assert!(
            absent_missing.contains("claim 9 claim-unproved"),
            "{absent_missing}"
        );
        assert_eq!(field(&absent, "occurrence"), occurrence);
        println!("CLAIM9_ABSENT claim 9 claim-unproved");

        let other = crate::succeed::run(
            &succession_export(),
            "cedar-lane-11 bramble provider/shade observed shade-next",
        )
        .expect("other succession");
        let other_text = stage_one::publish_succession(&other).expect("publish other");
        assert_ne!(crate::succeed::occurrence_of(&other_text), occurrence);
        assert_ne!(other_text, retained);
        let other_result = complete(&document);
        let other_missing = field(&other_result, "missing");
        assert!(
            other_missing.contains("claim 9 claim-unproved"),
            "{other_missing}"
        );
        assert_eq!(field(&other_result, "occurrence"), occurrence);
        println!("CLAIM9_OTHER claim 9 claim-unproved");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn document_for(log: &str) -> String {
        format!("sim-world-completion-evidence-v1\nsuccession\n{log}.\nedge 1 2\n")
    }

    fn publish_rows(log: &str) -> String {
        assert!(stage_one::begin_succession(), "succession open");
        let mut lines = log.lines();
        let version = lines.next().expect("version");
        assert_eq!(
            version,
            format!("WORLD_VERSION {}", env!("CARGO_PKG_VERSION"))
        );
        for line in lines {
            let record = crate::deliver::parse_datum(line).expect("datum");
            assert_eq!(crate::command_steps::render(&record), line, "round trip");
            stage_one::publish_succession(&record).expect("publish");
        }
        stage_one::read_succession().expect("retained")
    }

    fn bundle(
        first_case: &str,
        first_invokes: u64,
        second_invokes: u64,
        first_effects: u64,
        second_effects: u64,
    ) -> Datum {
        let first = record(first_case, first_invokes, first_effects, "held");
        let second = record("native", second_invokes, second_effects, "fixed");
        native_bundle_from_log(&format!("WORLD_VERSION 0.1.37\n{first}{second}")).expect("bundle")
    }

    fn record(case: &str, invokes: u64, effects: u64, detail: &str) -> String {
        format!(
            "#(world/recover-v1 (case \"{case}\") (detail \"{detail}\") (effects {effects}) (invokes {invokes}) (resident true) (subprocesses 0))\n"
        )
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

    fn succession_export() -> String {
        let version = env!("CARGO_PKG_VERSION");
        let rows = super::super::prove_closure::export_rows().expect("closure rows");
        format!(
            "\
export world/succession-export-v1
package sim-lib-world {version} registry
linux native
project bramble
input provider/widget observed widget-body
{rows}"
        )
    }

    fn owner_log() -> String {
        let version = env!("CARGO_PKG_VERSION");
        let record = crate::succeed::run(
            &succession_export(),
            "pin-release-commit bramble provider/shade observed shade-next",
        )
        .expect("succession");
        // Recovery supplies no seal count to the independent claim 15 checker.
        let succession = super::super::render_succession_without_counts(record, &["seal"]);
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
#(world/recover-v1 (case \"stop\") (detail \"held\") (effects 0) (invokes 8) (resident true) (subprocesses 0))
#(world/recover-v1 (case \"native\") (detail \"fixed\") (effects 0) (invokes 0) (resident true) (subprocesses 0))
"
        )
    }
}
