// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 12 binding for the first stored image.
//!
//! The expected line is the compiled image law. The retained line is the
//! converge-first, deliver-first, and land counts on each succession row.
//! Every succession row must be `world/succession-v1` and every row must
//! produce the same line. A gap, a disagreement, or a different byte
//! leaves claim 12 unproved. This module does not read the quiet counters,
//! the fresh line, the recovery record, the second-pass line, the stage
//! observation, a stage log line, the protected-use line, the delivery
//! line, the land pair, the closure, or the package line. It does not
//! admit claims 13 through 25.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::{Datum, Symbol};

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::image_claim;

/// Claim admissions after claim 12 has been considered.
///
/// Earlier admissions stay in order. Claim 12 is appended only when the
/// first-store counts match the compiled image law.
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
    let Ok(bound) = image_claim::admit(occurrence, retained.as_bytes(), expected.as_bytes()) else {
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
    let Datum::Vector(rows) = field(fields, "succession")? else {
        return None;
    };
    if rows.is_empty() {
        return None;
    }
    let mut retained = None;
    for record in rows {
        let row = node_fields(record, "world/succession-v1")?;
        let line = observed_line(row)?;
        if retained.as_ref().is_some_and(|kept| kept != &line) {
            return None;
        }
        retained = Some(line);
    }
    Some((retained?, law_line()))
}

fn law_line() -> String {
    "\
converge-first 1
deliver-first 1
land 1"
        .to_owned()
}

fn observed_line(row: &[(Symbol, Datum)]) -> Option<String> {
    let converge_first = number_field(row, "converge-first")?;
    let deliver_first = number_field(row, "deliver-first")?;
    let land = number_field(row, "land")?;
    Some(format!(
        "converge-first {converge_first}\ndeliver-first {deliver_first}\nland {land}"
    ))
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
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
    fn a_first_store_admits_claim_12() {
        let bundle = native_bundle_from_log(&log(1, 1)).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("image");
        assert_eq!(retained, expected);
        assert!(!expected.contains("recovery"), "{expected}");
        assert!(!expected.contains("holds"), "{expected}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 12);
    }

    #[test]
    fn a_zero_store_admits_nothing() {
        let bundle = native_bundle_from_log(&log(0, 0)).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("image");
        assert_ne!(retained, expected);
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_store_disagreement_admits_nothing() {
        let bundle = native_bundle_from_log(&log(1, 0)).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_succession_gap_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change \"pin-release-commit\") (converge-first 1) (deliver-first 1) (land 1) (project \"bramble\"))
#(world/succession-gap-v1 (reason \"native-uncommitted\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_quiet_line_without_store_counts_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (converge-second 0) (deliver-second 0) (holds 0) (recovery \"match\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_land_pair_without_store_counts_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change \"pin-release-commit\") (project \"bramble\"))
#(world/land-checkout-v1 (head \"e178aeacff702e626af81f3e92f9bd7facd17b2a\") (postimage-sha256 \"627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"e178aeacff702e626af81f3e92f9bd7facd17b2a\") (postimage-sha256 \"627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5\") (reason \"already-landed\") (writes 0))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_first_store_clears_claim_12_and_leaves_claim_17() {
        let carried = with_owner(&owner_log());
        let missing = field(&carried, "missing");
        for claim in 2..=16 {
            let label = format!("claim {claim} claim-unproved");
            assert!(!missing.contains(&label), "{missing}");
        }
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(missing.contains("claim 17 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 18 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 16 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    fn admissions_empty(bundle: &Datum) -> bool {
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            bundle,
            "occurrence-test",
        );
        admissions.is_empty()
    }

    fn log(first_land: u64, second_land: u64) -> String {
        format!(
            "WORLD_VERSION 0.1.37\n#(world/succession-v1 (change \"pin-release-commit\") (converge-first 1) (deliver-first 1) (holds 0) (land {first_land}) (project \"bramble\") (recovery \"match\"))\n#(world/succession-v1 (change \"pin-release-commit\") (converge-first 1) (deliver-first 1) (holds 0) (land {second_land}) (project \"bramble\") (recovery \"match\"))\n"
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
#(world/fresh-v1 (change \"{change}\") (effects 0) (linux \"native\") (project \"{project}\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"native\"))
#(world/fresh-v1 (change \"{change}\") (effects 0) (linux \"native\") (project \"{project}\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"native\"))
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
