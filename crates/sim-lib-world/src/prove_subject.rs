// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 24 binding for the stage subject digest.
//!
//! The admission function reads each stage-one record and compares its
//! subject digest with the compiled subject law. This module does not pass
//! either byte sequence into that function. Every stage-one row must be
//! `world/stage-one-v1` and every row must produce the same line. A gap, a
//! disagreement, or a different byte leaves claim 24 unproved. This module
//! does not read the author digest, the reviewer digest, the five refusal
//! fields, the cold-stage line, the stop detail, the preserve detail, the
//! replay record, the journal export, the warm marks, the seal count, the
//! host counters, the profile tokens, the image counts, the quiet counters,
//! the fresh line, the recovery record, the second-pass line, the stage
//! observation, a stage log line, the protected-use line, the delivery line,
//! the land pair, the closure, or the package line. It does not admit claim
//! 25 and it does not clear `claim 20 support-9` or `claim 21 support-10`.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::subject_claim;

/// Claim admissions after claim 24 has been considered.
///
/// Earlier admissions stay in order. Claim 24 is appended only when the
/// subject digest matches the compiled subject law.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Ok(bound) = subject_claim::admit(occurrence, bundle) else {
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
    let retained = subject_claim::retained_line(bundle)?;
    Some((retained, subject_claim::law_line()?))
}

#[cfg(test)]
fn law_line() -> String {
    subject_claim::law_line().expect("reviewed assay")
}

#[cfg(test)]
mod tests {
    use super::{extend, law_line, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::evidence::release_claim::subject_claim;
    use crate::stage_one;
    use sim_kernel::{Datum, Symbol};

    #[test]
    fn a_subject_row_admits_claim_24() {
        let row = subject_stage_line();
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("subject");
        assert_eq!(retained, expected);
        assert_eq!(retained, law_line());
        let digest = retained.strip_prefix("subject ").expect("subject");
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert!(!retained.contains("author"), "{retained}");
        assert!(!retained.contains("occurrence-test"), "{retained}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 24);
        let bound = subject_claim::admit("occurrence-test", &bundle).expect("admit");
        assert_eq!(bound.admission.claim, 24);
    }

    #[test]
    fn a_one_byte_subject_change_admits_nothing() {
        let row = subject_stage_line();
        let law = law_line();
        let hex = law.strip_prefix("subject ").expect("prefix");
        let changed = row.replacen(
            &format!("(subject \"{hex}\")"),
            &format!("(subject \"{hex}x\")"),
            1,
        );
        assert_ne!(changed, row);
        let text = format!("WORLD_VERSION 0.1.37\n{changed}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("subject");
        assert_ne!(retained, expected, "{retained}");
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_subject_disagreement_admits_nothing() {
        let row = subject_stage_line();
        let law = law_line();
        let hex = law.strip_prefix("subject ").expect("prefix");
        let mut bytes = hex.as_bytes().to_vec();
        bytes[63] = if bytes[63] == b'2' { b'3' } else { b'2' };
        let other = String::from_utf8(bytes).expect("utf8");
        assert_ne!(other, hex);
        let changed = row.replacen(
            &format!("(subject \"{hex}\")"),
            &format!("(subject \"{other}\")"),
            1,
        );
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n{changed}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_review_row_without_a_subject_admits_nothing() {
        let row = crate::command::render(&super::super::prove_stage::review_row());
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(subject_claim::admit("occurrence-test", &bundle).is_err());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_missing_subject_field_admits_nothing() {
        let row = subject_stage_line();
        let law = law_line();
        let hex = law.strip_prefix("subject ").expect("prefix");
        let changed = row.replacen(&format!(" (subject \"{hex}\")"), "", 1);
        assert_ne!(changed, row);
        let text = format!("WORLD_VERSION 0.1.37\n{changed}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_gap_row_admits_nothing() {
        let law = law_line();
        let hex = law.strip_prefix("subject ").expect("prefix").to_owned();
        let bundle = Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(
                Symbol::new("stage-one"),
                Datum::Vector(vec![Datum::Node {
                    tag: Symbol::qualified("world", "stage-one-gap-v1"),
                    fields: vec![(Symbol::new("subject"), Datum::String(hex))],
                }]),
            )],
        };
        assert!(scope_lines(&bundle).is_none());
        assert!(subject_claim::admit("occurrence-test", &bundle).is_err());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_semicolon_in_the_subject_admits_nothing() {
        let row = subject_stage_line();
        let law = law_line();
        let hex = law.strip_prefix("subject ").expect("prefix");
        let changed = row.replacen(
            &format!("(subject \"{hex}\")"),
            "(subject \"e88ea5d656f032a85b64e5484fddc5b3f8960e67b608ddfafffb4c240a7aa28;\")",
            1,
        );
        let text = format!("WORLD_VERSION 0.1.37\n{changed}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_refusal_row_without_a_subject_admits_nothing() {
        let row = crate::command::render(&super::super::prove_stage::refusal_row());
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(subject_claim::admit("occurrence-test", &bundle).is_err());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_cold_row_without_a_subject_admits_nothing() {
        let row = crate::command::render(&super::super::prove_stage::cold_row());
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(subject_claim::admit("occurrence-test", &bundle).is_err());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_stop_detail_without_a_subject_row_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/recover-v1 (case \"stop\") (detail \"ambiguous unreconciled unresolved changed same 1\") (effects 0) (invokes 1) (resident true) (subprocesses 0))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(subject_claim::admit("occurrence-test", &bundle).is_err());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_executed_stage_subject_matches_the_law() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        let stage = stage_one::execute_for("occurrence-test").expect("stage");
        let record = super::super::prove_stage::stage_one_record("occurrence-test", &stage);
        let bundle = Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(Symbol::new("stage-one"), Datum::Vector(vec![record]))],
        };
        let (retained, expected) = scope_lines(&bundle).expect("command subject");
        assert_eq!(retained, expected);
        assert_eq!(retained, law_line());
        assert!(!retained.contains("occurrence-test"), "{retained}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_subject_digest_clears_claim_24_and_leaves_support_10() {
        let carried = with_owner(&owner_log());
        let missing = field_text(&carried, "missing");
        for claim in 2..=24 {
            let label = format!("claim {claim} claim-unproved");
            assert!(!missing.contains(&label), "{missing}");
        }
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(missing.contains("claim 20 support-9"), "{missing}");
        assert!(missing.contains("claim 21 support-10"), "{missing}");
        assert!(!missing.contains("claim 25 claim-unproved"), "{missing}");
        assert_eq!(field_text(&carried, "domain"), "");
    }

    fn subject_stage_line() -> String {
        let row = crate::command::render(&super::super::prove_stage::review_row());
        let hex = law_line()
            .strip_prefix("subject ")
            .expect("subject law")
            .to_owned();
        assert_eq!(hex.len(), 64);
        assert!(!hex.contains('"'));
        assert!(row.ends_with(')'));
        let mut line = row;
        line.pop();
        line.push_str(&format!(" (subject \"{hex}\"))"));
        line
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

    fn preserve_record() -> String {
        let record = crate::converge::run("preserve").expect("preserve");
        let rendered = crate::command::render(&record);
        assert!(
            rendered
                .contains("(detail \"self-approval held 1 uncertain 1 same 1 later uncertain\")")
        );
        rendered
    }

    fn stop_record() -> String {
        let record = crate::recover::run("stop").expect("stop");
        let rendered = crate::command::render(&record);
        assert!(rendered.contains("(detail \"ambiguous unreconciled unresolved changed same 1\")"));
        rendered
    }

    fn with_owner(log: &str) -> Datum {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        let document = format!("sim-world-completion-evidence-v1\nsuccession\n{log}.\nedge 1 2\n");
        let before = complete(&document);
        assert_eq!(field_text(&before, "missing"), "claim 8 support-missing");
        let occurrence = field_text(&before, "occurrence");
        record_owner(&occurrence);
        let after = complete(&document);
        assert_eq!(field_text(&after, "occurrence"), occurrence);
        assert_eq!(field_text(&after, "domain"), "");
        let _ = std::fs::remove_dir_all(root);
        after
    }

    fn record_owner(occurrence: &str) {
        let stage = stage_one::execute_for(occurrence).expect("stage owner");
        let stage_record = super::super::prove_stage::stage_one_record(occurrence, &stage);
        let bundle = Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(Symbol::new("stage-one"), Datum::Vector(vec![stage_record]))],
        };
        let (retained, expected) = scope_lines(&bundle).expect("command subject");
        assert_eq!(retained, expected);
        assert_eq!(retained, law_line());
        assert!(!retained.contains(occurrence), "{retained}");
        stage_one::copied_prediction_is_refused("affected conclusion/01").expect("copied");
        stage_one::same_role_is_refused().expect("roles");
        stage_one::unreviewed_freeze_is_refused().expect("freeze");
        stage_one::short_bound_is_refused(10_000, 9_499, 7_000).expect("short");
        stage_one::swapped_set_is_refused().expect("swapped");
        let cold = crate::cold_stage::execute_for(occurrence).expect("cold owner");
        assert!(cold.reuse_disabled);
        let cold_record = super::super::prove_stage::cold_stage_record(occurrence, &cold);
        let cold_bundle = Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(Symbol::new("cold-stage"), Datum::Vector(vec![cold_record]))],
        };
        assert!(scope_lines(&cold_bundle).is_none());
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

    fn field_text(value: &Datum, name: &str) -> String {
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

    fn owner_log() -> String {
        let preserve = preserve_record();
        let stop = stop_record();
        let stage = subject_stage_line();
        let cold = crate::command::render(&super::super::prove_stage::cold_row());
        assert!(!stage.contains('\n'), "{stage}");
        assert!(!cold.contains('\n'), "{cold}");
        assert!(
            stage.contains(
                "(author \"77c3cfd480db29a1e3bdca9952f004d9e6c7de805481f164c5ef21d3b56d1ed2\")"
            ),
            "{stage}"
        );
        assert!(stage.contains("(copied \"refused\")"), "{stage}");
        assert!(cold.contains("(reuse-disabled true)"), "{cold}");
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
        let replay = replay_datum();
        let journal = journal_datum();
        format!(
            "\
WORLD_VERSION {version}
#(world/fresh-v1 (change \"{change}\") (effects 0) (linux \"native\") (project \"{project}\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"native\"))
#(world/fresh-v1 (change \"{change}\") (effects 0) (linux \"native\") (project \"{project}\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"native\"))
{preserve}
#(world/converge-v1 (case \"native\") (effects 0) (invokes 0) (resident true) (subprocesses 0))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"already-landed\") (writes 0))
{succession}
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
#(world/deliver-v1 (change \"{id}\") (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (publication \"deliver/native/{id}\") (realization \"native\") (resident true) (subprocesses 0))
#(world/protected-use-v1 (change \"{change}\") (grant \"issuer/product-purpose\") (installed-use \"world/product-use-v1\") (issuer \"issuer/private-component\") (producer \"performer/protected-producer\") (project \"{project}\") (purpose \"world/product-use-v1\") (shape \"world/config-v1\"))
{stop}
#(world/recover-v1 (case \"native\") (detail \"fixed\") (effects 0) (invokes 0) (resident true) (subprocesses 0))
{journal}
{replay}
{stage}
{cold}
"
        )
    }

    fn replay_datum() -> String {
        crate::journal::clear_export();
        let record = crate::journal::run("replay").expect("replay");
        let rendered = crate::command::render(&record);
        assert!(
            rendered.starts_with("#(world/journal-replay-v1 "),
            "{rendered}"
        );
        rendered
    }

    fn journal_datum() -> String {
        crate::journal::clear_export();
        crate::journal::run("replay").expect("replay");
        let export = crate::journal::take_export().expect("export");
        assert!(export.starts_with("journal-export-v1\n"), "{export}");
        let header = export.lines().next().expect("header");
        let telemetry = export
            .lines()
            .find_map(|line| line.strip_prefix("telemetry "))
            .expect("telemetry");
        let mut entries = Vec::new();
        for line in export.lines() {
            if line.starts_with("entry ") {
                assert!(!line.contains('"') && !line.contains('\\'), "{line}");
                entries.push(format!("\"{line}\""));
            }
        }
        assert!(entries.len() >= 2, "{export}");
        assert!(!header.contains('"') && !telemetry.contains('"'));
        format!(
            "#(world/journal-export-v1 (entries [{}]) (header \"{header}\") (telemetry \"{telemetry}\"))",
            entries.join(" ")
        )
    }

    fn quoted(record: &str, name: &str) -> String {
        let key = format!("({name} \"");
        let start = record.find(&key).expect(name) + key.len();
        let end = record[start..].find('"').expect("close");
        record[start..start + end].to_owned()
    }
}
