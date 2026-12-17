// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 5 binding for the protected-use law.
//!
//! The expected line is the succession project and change plus the
//! compiled producer, issuer, grant, purpose, installed use, and shape.
//! The retained line is the one protected-use record. A missing record,
//! a second record, a blank field, or a different byte leaves claim 5
//! unproved and does not change claims 1 through 4. This module does not
//! read the delivery line, the land pair, the closure, or the package line.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::protected_claim;

/// Claim admissions after claim 5 has been considered.
///
/// Earlier admissions stay in order. Claim 5 is appended only when the
/// protected-use record matches the compiled law for the succession subject.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Ok(bound) = protected_claim::admit(occurrence, bundle) else {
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
    protected_claim::scope_lines(bundle)
}

#[cfg(test)]
mod tests {
    use super::{extend, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::stage_one;
    use sim_kernel::Datum;

    const PROJECT: &str = "bramble";
    const CHANGE: &str = "pin-release-commit";
    const HASH: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";

    #[test]
    fn matching_role_labels_without_installed_use_leave_claim_5_open() {
        let bundle = bundle(PROJECT, CHANGE, "world/product-use-v1", 1);
        let (retained, expected) = scope_lines(&bundle).expect("use");
        assert_eq!(retained, expected);
        assert!(!expected.contains("deliver/native"), "{expected}");
        assert!(!expected.contains(HASH), "{expected}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_model_purpose_admits_nothing() {
        let bundle = bundle(PROJECT, CHANGE, "world/model-canary", 1);
        let (retained, expected) = scope_lines(&bundle).expect("use");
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
    fn a_second_protected_use_admits_nothing() {
        let bundle = bundle(PROJECT, CHANGE, "world/product-use-v1", 2);
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_delivery_without_protected_use_admits_nothing() {
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change \"{CHANGE}\") (project \"{PROJECT}\"))
#(world/deliver-v1 (change \"{CHANGE}\") (publication \"deliver/native/e6fd7b2628f1ec1fdc643e42ce0b43cfa29426a3debfdf67aa4222c46f8d02ce\"))
#(world/land-checkout-v1 (postimage-sha256 \"{HASH}\") (reason \"landed\") (writes 1))
"
        );
        let bundle = native_bundle_from_log(&log).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
    }

    #[test]
    fn a_disagreed_succession_subject_admits_nothing() {
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change \"{CHANGE}\") (project \"{PROJECT}\"))
#(world/succession-v1 (change \"{CHANGE}\") (project \"other\"))
{}
",
            use_record(PROJECT, CHANGE, "world/product-use-v1")
        );
        let bundle = native_bundle_from_log(&log).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
    }

    fn use_record(project: &str, change: &str, purpose: &str) -> String {
        format!(
            "#(world/protected-use-v1 (change \"{change}\") (grant \"issuer/product-purpose\") (installed-use \"world/product-use-v1\") (issuer \"issuer/private-component\") (producer \"performer/protected-producer\") (project \"{project}\") (purpose \"{purpose}\") (shape \"world/config-v1\"))"
        )
    }

    fn bundle(project: &str, change: &str, purpose: &str, copies: usize) -> Datum {
        let mut records = String::new();
        for _ in 0..copies {
            records.push_str(&use_record(project, change, purpose));
            records.push('\n');
        }
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change \"{change}\") (project \"{project}\"))
#(world/deliver-v1 (publication \"deliver/native/e6fd7b2628f1ec1fdc643e42ce0b43cfa29426a3debfdf67aa4222c46f8d02ce\"))
#(world/land-checkout-v1 (postimage-sha256 \"{HASH}\") (reason \"already-landed\") (writes 0))
{records}"
        );
        native_bundle_from_log(&log).expect("bundle")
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

    fn change_line() -> &'static str {
        "pin-release-commit bramble provider/shade observed shade-next"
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

    fn with_bond(log: &str, run_producer: bool) -> Datum {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        let produced;
        let log = if run_producer {
            assert!(stage_one::begin_succession());
            for line in log.lines().filter(|line| {
                line.starts_with("#(") && !line.starts_with("#(world/protected-use-v1 ")
            }) {
                let row = crate::deliver::parse_datum(line).expect("fixture row");
                stage_one::note_if_open(row).expect("retain fixture");
            }
            let lib = crate::WorldCommandLib::new().expect("world");
            let receipt =
                crate::command::dispatch_argv(&lib, &argv(&["sim", "produce", change_line()]))
                    .expect("installed producer");
            assert!(
                matches!(receipt, Datum::Node { tag, .. } if tag.as_qualified_str() == "world/protected-production-v1")
            );
            produced = stage_one::read_succession().expect("producer log");
            produced.as_str()
        } else {
            log
        };
        let document = document(log);
        let before = complete(&document);
        assert_eq!(field(&before, "missing"), "claim 8 support-missing");
        let occurrence = field(&before, "occurrence");
        stage_one::execute_for(&occurrence).expect("stage owner");
        let after = complete(&document);
        assert_eq!(field(&after, "occurrence"), occurrence);
        assert_eq!(field(&after, "domain"), "");
        let _ = std::fs::remove_dir_all(root);
        after
    }

    fn quoted(record: &str, name: &str) -> String {
        let key = format!("({name} \"");
        let start = record.find(&key).unwrap_or_else(|| panic!("{name}")) + key.len();
        let end = record[start..].find('"').expect("close");
        record[start..start + end].to_owned()
    }

    fn succession_from(export: &str) -> String {
        let record = crate::succeed::run(export, change_line()).expect("succession");
        crate::command::render(&record)
    }

    fn protected_log(purpose: &str) -> String {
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
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{HASH}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{HASH}\") (reason \"already-landed\") (writes 0))
{succession}
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
#(world/deliver-v1 (change \"{id}\") (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (publication \"deliver/native/{id}\") (realization \"native\") (resident true) (subprocesses 0))
{}
",
            use_record(&project, &change, purpose)
        )
    }

    #[test]
    fn a_protected_use_clears_claim_5_and_leaves_claim_6() {
        let carried = with_bond(&protected_log("world/product-use-v1"), true);
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 3 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 4 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 5 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 6 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_replaced_purpose_leaves_claim_5_unproved() {
        let carried = with_bond(&protected_log("world/model-canary"), false);
        let missing = field(&carried, "missing");
        assert!(missing.contains("claim 4 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 5 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    fn hex_identity(line: &str, name: &str) -> bool {
        let key = format!("({name} \"");
        let Some(start) = line.find(&key) else {
            return false;
        };
        let rest = &line[start + key.len()..];
        let Some(end) = rest.find('"') else {
            return false;
        };
        let id = &rest[..end];
        id.len() == 64
            && id
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }

    fn succeed_twice(export: &str, change: &str) {
        let world = crate::WorldCommandLib::new().expect("world");
        for _ in 0..2 {
            world
                .run(&argv(&["sim", "succeed", export, change]))
                .expect("succeed");
        }
    }

    #[test]
    fn an_open_succession_retains_one_compiled_protected_use() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        assert!(stage_one::begin_succession());
        let export = export_at(env!("CARGO_PKG_VERSION"));
        succeed_twice(&export, change_line());
        let log = stage_one::read_succession().expect("log");
        let uses = log
            .lines()
            .filter(|line| line.starts_with("#(world/protected-use-v1"))
            .collect::<Vec<_>>();
        assert_eq!(uses.len(), 1, "{log}");
        assert_eq!(log.matches("#(world/succession-v1 ").count(), 2, "{log}");
        for name in ["credential", "qualification", "artifact", "grant-id"] {
            assert!(hex_identity(uses[0], name), "{name} in {}", uses[0]);
        }
        let occurrence = crate::succeed::occurrence_of(&log);
        stage_one::execute_for(&occurrence).expect("stage");
        let carried = complete(&document(&log));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 5 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_supplied_protected_use_row_is_not_replaced() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        assert!(stage_one::begin_succession());
        let supplied = use_record(PROJECT, CHANGE, "world/model-canary");
        let row = crate::deliver::parse_datum(&supplied).expect("supplied row");
        stage_one::note_if_open(row).expect("note");
        let export = export_at(env!("CARGO_PKG_VERSION"));
        succeed_twice(&export, change_line());
        let log = stage_one::read_succession().expect("log");
        let uses = log
            .lines()
            .filter(|line| line.starts_with("#(world/protected-use-v1"))
            .count();
        assert_eq!(uses, 1, "{log}");
        assert!(log.contains("world/model-canary"), "{log}");
        assert!(!log.contains("(credential \""), "{log}");
        let missing = field(&complete(&document(&log)), "missing");
        assert!(missing.contains("claim 5 claim-unproved"), "{missing}");
        let _ = std::fs::remove_dir_all(root);
    }
}
