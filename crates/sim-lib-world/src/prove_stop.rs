// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 20 binding for the stop recovery detail.
//!
//! The admission function reads each recovery record and compares a stop
//! detail with the compiled stop law. This module does not pass either
//! byte sequence into that function. Every recovery row must be
//! `world/recover-v1`. A native row is skipped. A gap, a missing detail,
//! a disagreement, or a different byte leaves claim 20 unproved. This
//! module does not read the preserve detail, the journal export, the
//! replay record, the warm marks, the seal count, the host counters, the
//! profile tokens, the image counts, the quiet counters, the fresh line,
//! the recovery counters, the second-pass line, the stage observation, a
//! stage log line, the protected-use line, the delivery line, the land
//! pair, the closure, or the package line. It does not admit claims 21
//! through 25 and it does not clear `claim 20 support-9`.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::stop_claim;

/// Claim admissions after claim 20 has been considered.
///
/// Earlier admissions stay in order. Claim 20 is appended only when the
/// admission function reads a matching stop detail.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Ok(bound) = stop_claim::admit(occurrence, bundle) else {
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
    let retained = stop_claim::retained_line(bundle)?;
    Some((retained, stop_claim::law_line()))
}

#[cfg(test)]
mod tests {
    use super::{extend, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::evidence::release_claim::stop_claim;
    use crate::stage_one;
    use sim_kernel::{Datum, Symbol};

    #[test]
    fn a_stop_detail_admits_claim_20() {
        let row = stop_record();
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("preserve");
        assert_eq!(retained, expected);
        assert_eq!(retained, stop_claim::law_line());
        assert!(!retained.contains("invokes"), "{retained}");
        assert!(!retained.contains("effects"), "{retained}");
        assert!(!retained.contains("fixed"), "{retained}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 20);
        let bound = stop_claim::admit("occurrence-test", &bundle).expect("admit");
        assert_eq!(bound.admission.claim, 20);
    }

    #[test]
    fn a_native_detail_admits_nothing() {
        let text = format!(
            "WORLD_VERSION 0.1.37\n{}\n{}\n",
            native_row("fixed"),
            native_row("retained")
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_native_row_beside_stop_still_admits_claim_20() {
        let row = stop_record();
        let text = format!(
            "WORLD_VERSION 0.1.37\n{row}\n{}\n{}\n",
            native_row("fixed"),
            native_row("retained")
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("preserve");
        assert_eq!(retained, expected);
        assert!(!retained.contains("fixed"), "{retained}");
        assert!(!retained.contains("retained"), "{retained}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 20);
    }

    #[test]
    fn a_stop_row_without_a_detail_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/recover-v1 (case \"stop\") (effects 0) (invokes 8) (resident true) (subprocesses 0))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_one_byte_detail_change_admits_nothing() {
        let row = stop_record().replace("changed", "changxd");
        let bundle =
            native_bundle_from_log(&format!("WORLD_VERSION 0.1.37\n{row}\n")).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("preserve");
        assert_ne!(retained, expected);
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_detail_disagreement_admits_nothing() {
        let row = stop_record();
        let changed = row.replace("changed", "changxd");
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n{changed}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_semicolon_in_the_detail_admits_nothing() {
        let row = stop_record().replace("changed", "changed;");
        let bundle =
            native_bundle_from_log(&format!("WORLD_VERSION 0.1.37\n{row}\n")).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn an_empty_detail_admits_nothing() {
        let bundle = bundle_of(vec![recover_node("stop", Some(""))]);
        assert!(stop_claim::retained_line(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_newline_in_the_detail_admits_nothing() {
        let bundle = bundle_of(vec![recover_node(
            "stop",
            Some("ambiguous unreconciled unresolved\nchanged same 1"),
        )]);
        assert!(stop_claim::retained_line(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_non_graphic_detail_byte_admits_nothing() {
        let bundle = bundle_of(vec![recover_node(
            "stop",
            Some("ambiguous unreconciled unresolved changed\u{1} same 1"),
        )]);
        assert!(stop_claim::retained_line(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_gap_row_admits_nothing() {
        let row = stop_record();
        let text = format!(
            "WORLD_VERSION 0.1.37\n{row}\n#(world/recover-gap-v1 (case \"stop\") (reason \"bound\"))\n"
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_different_invoke_count_still_admits_claim_20() {
        let row = with_invokes(&stop_record(), "9");
        let bundle =
            native_bundle_from_log(&format!("WORLD_VERSION 0.1.37\n{row}\n")).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("preserve");
        assert_eq!(retained, expected);
        assert!(!retained.contains("invokes"), "{retained}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 20);
    }

    #[test]
    fn a_stop_detail_clears_claim_20_and_leaves_support_9() {
        let carried = with_owner(&owner_log());
        let missing = field_text(&carried, "missing");
        for claim in 2..=20 {
            let label = format!("claim {claim} claim-unproved");
            assert!(!missing.contains(&label), "{missing}");
        }
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(missing.contains("claim 20 support-9"), "{missing}");
        assert!(missing.contains("claim 21 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 20 claim-unproved"), "{missing}");
        assert_eq!(field_text(&carried, "domain"), "");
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
        let Datum::Node { tag, fields } = &record else {
            panic!("preserve record");
        };
        assert_eq!(tag.as_qualified_str(), "world/converge-v1");
        assert_eq!(text_field(fields, "case"), "preserve");
        assert_eq!(
            text_field(fields, "detail"),
            "self-approval held 1 uncertain 1 same 1 later uncertain"
        );
        assert_eq!(number_field(fields, "effects"), "0");
        assert_eq!(number_field(fields, "subprocesses"), "0");
        assert!(bool_field(fields, "resident"));
        assert_ne!(number_field(fields, "invokes"), "0");
        let rendered = crate::command::render(&record);
        assert!(rendered.starts_with("#(world/converge-v1 "), "{rendered}");
        assert!(
            rendered
                .contains("(detail \"self-approval held 1 uncertain 1 same 1 later uncertain\")"),
            "{rendered}"
        );
        assert!(!rendered.contains('\n'), "{rendered}");
        rendered
    }

    fn stop_record() -> String {
        let record = crate::recover::run("stop").expect("stop");
        let Datum::Node { tag, fields } = &record else {
            panic!("stop record");
        };
        assert_eq!(tag.as_qualified_str(), "world/recover-v1");
        assert_eq!(text_field(fields, "case"), "stop");
        assert_eq!(text_field(fields, "detail"), stop_claim::law_line());
        assert_eq!(number_field(fields, "effects"), "0");
        assert_eq!(number_field(fields, "subprocesses"), "0");
        assert!(bool_field(fields, "resident"));
        assert_ne!(number_field(fields, "invokes"), "0");
        let rendered = crate::command::render(&record);
        assert!(rendered.starts_with("#(world/recover-v1 "), "{rendered}");
        assert!(
            rendered.contains("(detail \"ambiguous unreconciled unresolved changed same 1\")"),
            "{rendered}"
        );
        assert!(!rendered.contains('\n'), "{rendered}");
        rendered
    }

    fn native_row(detail: &str) -> String {
        format!(
            "#(world/recover-v1 (case \"native\") (detail \"{detail}\") (effects 0) (invokes 0) (resident true) (subprocesses 0))"
        )
    }

    fn with_invokes(line: &str, invokes: &str) -> String {
        let marker = "(invokes ";
        let start = line.find(marker).expect("invokes");
        let end = line[start..].find(')').expect("close") + start;
        format!("{}(invokes {invokes}){}", &line[..start], &line[end + 1..])
    }

    fn recover_node(case: &str, detail: Option<&str>) -> Datum {
        let mut fields = vec![(Symbol::new("case"), Datum::String(case.to_owned()))];
        if let Some(detail) = detail {
            fields.push((Symbol::new("detail"), Datum::String(detail.to_owned())));
        }
        Datum::Node {
            tag: Symbol::qualified("world", "recover-v1"),
            fields,
        }
    }

    fn bundle_of(rows: Vec<Datum>) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(Symbol::new("recover"), Datum::Vector(rows))],
        }
    }

    fn text_field(fields: &[(Symbol, Datum)], name: &str) -> String {
        for (symbol, value) in fields {
            if symbol.as_qualified_str() == name {
                let Datum::String(text) = value else {
                    panic!("{name}");
                };
                return text.clone();
            }
        }
        panic!("missing {name}");
    }

    fn number_field(fields: &[(Symbol, Datum)], name: &str) -> String {
        for (symbol, value) in fields {
            if symbol.as_qualified_str() == name {
                let Datum::Number(number) = value else {
                    panic!("{name}");
                };
                return number.canonical.clone();
            }
        }
        panic!("missing {name}");
    }

    fn bool_field(fields: &[(Symbol, Datum)], name: &str) -> bool {
        for (symbol, value) in fields {
            if symbol.as_qualified_str() == name {
                let Datum::Bool(flag) = value else {
                    panic!("{name}");
                };
                return *flag;
            }
        }
        panic!("missing {name}");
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
        let (case, reason, replay_head, corrupt, records) = replay_parts();
        let replay = replay_datum(&case, &reason, &replay_head, &corrupt, &records);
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
"
        )
    }

    fn replay_parts() -> (String, String, String, String, String) {
        crate::journal::clear_export();
        let record = crate::journal::run("replay").expect("replay");
        let Datum::Node { tag, fields } = &record else {
            panic!("replay record");
        };
        assert_eq!(tag.as_qualified_str(), "world/journal-replay-v1");
        (
            text_field(fields, "case"),
            text_field(fields, "reason"),
            text_field(fields, "head"),
            text_field(fields, "corrupt"),
            number_field(fields, "records"),
        )
    }

    fn replay_datum(case: &str, reason: &str, head: &str, corrupt: &str, records: &str) -> String {
        assert!(records.bytes().all(|byte| byte.is_ascii_digit()));
        format!(
            "#(world/journal-replay-v1 (case \"{case}\") (corrupt \"{corrupt}\") (head \"{head}\") (reason \"{reason}\") (records {records}))"
        )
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
