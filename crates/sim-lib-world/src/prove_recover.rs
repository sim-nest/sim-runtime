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
//! unproved. This module does not read the second-pass line, the stage
//! observation, a stage log line, the protected-use line, the delivery
//! line, the land pair, the closure, or the package line. It does not
//! admit claims 10 through 25.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::{Datum, Symbol};

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::recover_claim;

/// Claim admissions after claim 9 has been considered.
///
/// Earlier admissions stay in order. Claim 9 is appended only when the
/// recovery pair matches the compiled law.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Some((retained, expected)) = scope_lines(bundle) else {
        return (admissions, checks);
    };
    if retained.as_bytes() != expected.as_bytes() {
        return (admissions, checks);
    }
    let Ok(bound) = recover_claim::admit(occurrence, retained.as_bytes(), expected.as_bytes())
    else {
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

fn scope_lines(bundle: &Datum) -> Option<(String, String)> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let [first, second] = exact_pair(fields, "recover", "world/recover-v1")?;
    let first_case = string_field(first, "case")?;
    let first_invokes = number_field(first, "invokes")?;
    if !first_case_law(&first_case) || first_invokes == 0 {
        return None;
    }
    let retained = observed_line(first, second)?;
    Some((retained, law_line()))
}

fn first_case_law(case: &str) -> bool {
    matches!(case, "stop" | "admit" | "descent" | "image" | "plan")
}

fn law_line() -> String {
    "\
first-effects 0
second-case native
second-invokes 0
second-effects 0"
        .to_owned()
}

fn observed_line(first: &[(Symbol, Datum)], second: &[(Symbol, Datum)]) -> Option<String> {
    let first_effects = number_field(first, "effects")?;
    let second_case = string_field(second, "case")?;
    let second_invokes = number_field(second, "invokes")?;
    let second_effects = number_field(second, "effects")?;
    if second_case.is_empty() {
        return None;
    }
    Some(format!(
        "first-effects {first_effects}\nsecond-case {second_case}\nsecond-invokes {second_invokes}\nsecond-effects {second_effects}"
    ))
}

fn exact_pair<'a>(
    fields: &'a [(Symbol, Datum)],
    vector: &str,
    tag: &str,
) -> Option<[&'a [(Symbol, Datum)]; 2]> {
    let Datum::Vector(records) = field(fields, vector)? else {
        return None;
    };
    if records.len() != 2 {
        return None;
    }
    Some([
        node_fields(&records[0], tag)?,
        node_fields(&records[1], tag)?,
    ])
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

fn string_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name)? {
        Datum::String(value) => Some(value.clone()),
        _ => None,
    }
}

fn number_field(fields: &[(Symbol, Datum)], name: &str) -> Option<u64> {
    match field(fields, name)? {
        Datum::Number(value) => value.canonical.parse().ok(),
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

#[cfg(test)]
mod tests {
    use super::{extend, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::stage_one;
    use sim_kernel::Datum;

    #[test]
    fn a_matching_recover_admits_claim_9() {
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
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 9);
    }

    #[test]
    fn a_other_law_case_admits_claim_9() {
        let bundle = bundle("admit", 4, 0, 0, 0);
        let (retained, expected) = scope_lines(&bundle).expect("recover");
        assert_eq!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 9);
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
    fn a_recover_pair_clears_claim_9_and_leaves_claim_10() {
        let carried = with_owner(&owner_log());
        let missing = field(&carried, "missing");
        for claim in 2..=9 {
            let label = format!("claim {claim} claim-unproved");
            assert!(!missing.contains(&label), "{missing}");
        }
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(missing.contains("claim 10 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 15 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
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
#(world/recover-v1 (case \"stop\") (detail \"held\") (effects 0) (invokes 8) (resident true) (subprocesses 0))
#(world/recover-v1 (case \"native\") (detail \"fixed\") (effects 0) (invokes 0) (resident true) (subprocesses 0))
"
        )
    }
}
