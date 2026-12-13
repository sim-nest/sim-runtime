// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 6 binding for the recorded stage observation.
//!
//! The expected line is the compiled stage law for the completion
//! occurrence. The retained line is the stage proof the owner recorded
//! for that occurrence. A missing proof, a second stage body, a second
//! cold body, or a different byte leaves claim 6 unproved. A stage row in
//! the succession log is not that proof. This module does not read the
//! protected-use line, the delivery line, the land pair, the closure, or
//! the package line.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission, NativeStageProof};
use crate::evidence::release_claim::stage_claim;

/// Claim admissions after claim 6 has been considered.
///
/// Earlier admissions stay in order. Claim 6 is appended only when the
/// recorded stage observation matches the compiled law for `occurrence`.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    _bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Some((retained, expected)) = scope_lines(occurrence) else {
        return (admissions, checks);
    };
    if retained.as_bytes() != expected.as_bytes() {
        return (admissions, checks);
    }
    let Ok(bound) = stage_claim::admit(occurrence, retained.as_bytes(), expected.as_bytes()) else {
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

fn scope_lines(occurrence: &str) -> Option<(String, String)> {
    if !one_recorded(occurrence) {
        return None;
    }
    let proof = NativeStageProof::recorded_for(occurrence)?;
    let retained = proof.observed_stage_line()?;
    let expected = NativeStageProof::stage_law_line(occurrence);
    Some((retained, expected))
}

fn one_recorded(occurrence: &str) -> bool {
    if occurrence.is_empty() || occurrence.contains('|') || occurrence.contains('\n') {
        return false;
    }
    let pairs = crate::stage_one::recorded_pairs();
    let stage_prefix = format!("stage-one|{occurrence}|");
    let cold_prefix = format!("cold-stage|{occurrence}|");
    let stages = pairs
        .iter()
        .filter(|(_, body)| body.starts_with(&stage_prefix))
        .count();
    let colds = pairs
        .iter()
        .filter(|(_, body)| body.starts_with(&cold_prefix))
        .count();
    stages == 1 && colds == 1
}

#[cfg(test)]
mod tests {
    use super::extend;
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::stage_one;
    use sim_kernel::Datum;

    #[test]
    fn a_stage_log_line_admits_nothing() {
        let log = "\
WORLD_VERSION 0.1.37
#(world/stage-one-v1 (d1 10000) (d2 9500) (d4 7000) (denominator 40) (frozen true))
#(world/cold-stage-v1 (d1 10000) (d2 9500) (d4 7000) (denominator 29) (false-reuse 0) (reuse-disabled true))
";
        let bundle = native_bundle_from_log(log).expect("bundle");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_recorded_stage_observation_clears_claim_6_and_leaves_claim_7() {
        let carried = with_owner(&protected_log());
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 3 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 4 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 5 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 6 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 7 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    fn with_owner(log: &str) -> Datum {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        let document = document(log);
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

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().copied().map(str::to_owned).collect()
    }

    fn document(log: &str) -> String {
        format!("sim-world-completion-evidence-v1\nsuccession\n{log}.\nedge 1 2\n")
    }

    fn complete(document: &str) -> Datum {
        super::super::ProveCommandLib::new()
            .run(&argv(&["prove", "complete", document]))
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
        let start = record.find(&key).unwrap_or_else(|| panic!("{name}")) + key.len();
        let end = record[start..].find('"').expect("close");
        record[start..start + end].to_owned()
    }

    fn protected_log() -> String {
        let version = env!("CARGO_PKG_VERSION");
        let rows = super::super::prove_closure::export_rows().expect("closure rows");
        let export = format!("{}{rows}", export_at(version));
        let succession = succession_from(&export);
        let id = quoted(&succession, "change-id");
        let project = quoted(&succession, "project");
        let change = quoted(&succession, "change");
        assert_eq!(id.len(), 64, "{id}");
        let head = "e178aeacff702e626af81f3e92f9bd7facd17b2a";
        format!(
            "\
WORLD_VERSION {version}
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5\") (reason \"already-landed\") (writes 0))
{succession}
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
#(world/deliver-v1 (change \"{id}\") (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (publication \"deliver/native/{id}\") (realization \"native\") (resident true) (subprocesses 0))
#(world/protected-use-v1 (change \"{change}\") (grant \"issuer/product-purpose\") (installed-use \"world/product-use-v1\") (issuer \"issuer/private-component\") (producer \"performer/protected-producer\") (project \"{project}\") (purpose \"world/product-use-v1\") (shape \"world/config-v1\"))
#(world/stage-one-v1 (d2 9501))
"
        )
    }

    fn export_at(version: &str) -> String {
        format!(
            "\
export world/succession-export-v1
package sim-lib-world {version} registry
linux native
project bramble
input provider/widget observed widget-body
"
        )
    }

    fn succession_from(export: &str) -> String {
        let record = crate::succeed::run(
            export,
            "pin-release-commit bramble provider/shade observed shade-next",
        )
        .expect("succession");
        crate::command::render(&record)
    }
}
