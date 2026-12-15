// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 17 binding for the journal export.
//!
//! The expected line is the compiled journal law. The retained line is the
//! header, the telemetry, and the entry tail derived from the retained
//! entry lines. A tail field admits nothing, including a repeated tail
//! name. An entry that contains a line break admits nothing. Every journal
//! row must be `world/journal-export-v1` and every row must produce the
//! same line. A gap, a disagreement, or a different byte leaves claim 17
//! unproved. This module does not read the warm marks, the seal count, the
//! host counters, the profile tokens, the image counts, the quiet counters,
//! the fresh line, the recovery record, the second-pass line, the stage
//! observation, a stage log line, the protected-use line, the delivery
//! line, the land pair, the closure, or the package line. It does not admit
//! claims 18 through 25 and it does not clear `claim 20 support-9`.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::journal_claim;

/// Claim admissions after claim 17 has been considered.
///
/// Earlier admissions stay in order. Claim 17 is appended only when the
/// journal export matches the compiled journal law.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Ok(bound) = journal_claim::admit(occurrence, bundle) else {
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
    journal_claim::scope_lines(bundle)
}

#[cfg(test)]
fn law_line() -> String {
    journal_claim::law_line()
}

#[cfg(test)]
mod tests {
    use super::{extend, law_line, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::evidence::release_claim::journal_claim;
    use crate::stage_one;
    use sim_kernel::Datum;

    #[test]
    fn the_loaded_journal_replay_retains_both_checker_inputs() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
        let world = crate::WorldCommandLib::new().expect("world");
        let replay = ["world", "journal", "replay"].map(str::to_owned);
        let closed = world.run(&replay).expect("closed replay");
        assert!(stage_one::read_succession().is_none());
        world
            .run(&["world", "retain"].map(str::to_owned))
            .expect("open");
        assert_eq!(world.run(&replay).expect("replay"), closed);
        let log = stage_one::read_succession().expect("retained replay");
        assert_eq!(log.lines().count(), 3);
        let occurrence = crate::succeed::occurrence_of(&log);
        let bundle = native_bundle_from_log(&log).expect("bundle");
        journal_claim::admit(&occurrence, &bundle).expect("export checker");
        crate::evidence::release_claim::replay_claim::admit(&occurrence, &bundle)
            .expect("replay checker");
        let export = crate::journal::take_export().expect("raw export");
        let (_, _, entries) = export_parts(&export);
        for line in entries {
            assert!(log.contains(&line));
        }
        std::fs::remove_dir_all(root).expect("retire fixture");
    }

    #[test]
    fn a_replay_export_admits_claim_17() {
        let export = replay_export();
        assert_ne!(export, law_line());
        assert!(export.contains("subject "), "{export}");
        let (header, telemetry, entries) = export_parts(&export);
        let row = journal_datum(&header, &telemetry, &entries);
        assert!(!row.contains("(tail "), "{row}");
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("journal");
        assert_eq!(retained, expected);
        assert_eq!(
            retained,
            "journal-export-v1\ntelemetry side-channel\nentry-tail 0"
        );
        assert!(!retained.contains("subject"), "{retained}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 17);
        let bound = journal_claim::admit("occurrence-test", &bundle).expect("admit");
        assert_eq!(bound.admission.claim, 17);
    }

    #[test]
    fn a_one_byte_export_change_admits_nothing() {
        let export = replay_export();
        let (header, telemetry, entries) = export_parts(&export);
        let shifted = shift_entry_tails(&entries);
        let cases = [
            journal_datum(&format!("{header}x"), &telemetry, &entries),
            journal_datum(&header, &format!("{telemetry}x"), &entries),
            journal_datum(&header, &telemetry, &shifted),
        ];
        for row in cases {
            let text = format!("WORLD_VERSION 0.1.37\n{row}\n");
            let bundle = native_bundle_from_log(&text).expect("bundle");
            let (retained, expected) = scope_lines(&bundle).expect("journal");
            assert_ne!(retained, expected, "{retained}");
            assert!(admissions_empty(&bundle));
        }
    }

    #[test]
    fn a_journal_disagreement_admits_nothing() {
        let export = replay_export();
        let (header, telemetry, entries) = export_parts(&export);
        let changed = format!("{telemetry}x");
        let text = format!(
            "WORLD_VERSION 0.1.37\n{}\n{}\n",
            journal_datum(&header, &telemetry, &entries),
            journal_datum(&header, &changed, &entries)
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_duplicate_header_admits_nothing() {
        let export = replay_export();
        let (header, telemetry, entries) = export_parts(&export);
        let rendered = entries
            .iter()
            .map(|entry| format!("\"{entry}\""))
            .collect::<Vec<_>>()
            .join(" ");
        let text = format!(
            "WORLD_VERSION 0.1.37\n#(world/journal-export-v1 (entries [{rendered}]) (header \"{header}\") (header \"{header}\") (telemetry \"{telemetry}\"))\n"
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_numeric_tail_admits_nothing() {
        let export = replay_export();
        let (header, telemetry, entries) = export_parts(&export);
        let rendered = entries
            .iter()
            .map(|entry| format!("\"{entry}\""))
            .collect::<Vec<_>>()
            .join(" ");
        let text = format!(
            "WORLD_VERSION 0.1.37\n#(world/journal-export-v1 (entries [{rendered}]) (header \"{header}\") (tail 0) (telemetry \"{telemetry}\"))\n"
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn other_rows_without_a_journal_export_admit_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/fresh-v1 (change \"shade-next\") (linux \"native\") (project \"bramble\") (resident true) (seal \"unclaimed\") (succession \"native\"))
#(world/succession-v1 (closed \"linux\") (converge-first 1) (converge-second 0) (deliver-first 1) (deliver-second 0) (effects 0) (holds 0) (land 1) (linux \"native\") (record \"warm false; fixture-change false\") (recovery \"match\") (resident true) (seal 2) (subprocesses 0))
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (realization \"native\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(journal_claim::admit("occurrence-test", &bundle).is_err());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_tail_field_without_entries_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/journal-export-v1 (header \"journal-export-v1\") (telemetry \"side-channel\") (tail \"0\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(journal_claim::admit("occurrence-test", &bundle).is_err());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn two_tail_fields_admit_nothing() {
        let export = replay_export();
        let (header, telemetry, entries) = export_parts(&export);
        let row = journal_datum(&header, &telemetry, &entries);
        assert!(row.ends_with(')'));
        let with_tails = format!("{} (tail \"0\") (tail \"1\"))", &row[..row.len() - 1]);
        let text = format!("WORLD_VERSION 0.1.37\n{with_tails}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(journal_claim::admit("occurrence-test", &bundle).is_err());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn an_embedded_line_break_admits_nothing() {
        let export = replay_export();
        let (header, telemetry, entries) = export_parts(&export);
        let (body, tail) = entries[0].rsplit_once(' ').expect("tail");
        let broken = [
            format!("{body} 1\neffects 0"),
            format!("{body} 1\n{body} {tail}"),
        ];
        for smuggled in broken {
            assert!(smuggled.contains('\n'), "{smuggled}");
            let record = format!(
                "#(world/journal-export-v1 (entries [\"{smuggled}\"]) (header \"{header}\") (telemetry \"{telemetry}\"))"
            );
            let bundle = bundle_from_record(&record);
            assert!(scope_lines(&bundle).is_none(), "{smuggled}");
            assert!(journal_claim::admit("occurrence-test", &bundle).is_err());
            assert!(admissions_empty(&bundle));
        }
    }

    #[test]
    fn a_unicode_line_separator_admits_nothing() {
        let export = replay_export();
        let (header, telemetry, entries) = export_parts(&export);
        let (body, _tail) = entries[0].rsplit_once(' ').expect("tail");
        for separator in ['\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}'] {
            let smuggled = format!("{body} 1{separator}effects 0");
            assert!(smuggled.contains(separator), "{smuggled:?}");
            assert_eq!(smuggled.rsplit(' ').next(), Some("0"), "{smuggled:?}");
            let record = format!(
                "#(world/journal-export-v1 (entries [\"{smuggled}\"]) (header \"{header}\") (telemetry \"{telemetry}\"))"
            );
            let bundle = bundle_from_record(&record);
            assert!(scope_lines(&bundle).is_none(), "{separator:?}");
            assert!(journal_claim::admit("occurrence-test", &bundle).is_err());
            assert!(admissions_empty(&bundle));
        }
    }

    #[test]
    fn an_entry_tail_disagreement_admits_nothing() {
        let export = replay_export();
        let (header, telemetry, entries) = export_parts(&export);
        let mut changed = entries.clone();
        let last = changed.last_mut().expect("entry");
        let (body, tail) = last.rsplit_once(' ').expect("tail");
        *last = format!("{body} {tail}x");
        let row = journal_datum(&header, &telemetry, &changed);
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_journal_export_clears_claim_17_and_leaves_claim_18() {
        let carried = with_owner(&owner_log());
        let missing = field_text(&carried, "missing");
        for claim in 2..=17 {
            let label = format!("claim {claim} claim-unproved");
            assert!(!missing.contains(&label), "{missing}");
        }
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(missing.contains("claim 18 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 19 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 17 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 20 support-9"), "{missing}");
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

    fn replay_export() -> String {
        crate::journal::clear_export();
        crate::journal::run("replay").expect("replay");
        crate::journal::take_export().expect("export")
    }

    fn export_parts(export: &str) -> (String, String, Vec<String>) {
        assert!(export.starts_with("journal-export-v1\n"), "{export}");
        let header = export.lines().next().expect("header").to_owned();
        let telemetry = export
            .lines()
            .find_map(|line| line.strip_prefix("telemetry "))
            .expect("telemetry")
            .to_owned();
        let entries = export
            .lines()
            .filter(|line| line.starts_with("entry "))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert!(entries.len() >= 2, "{export}");
        let tails = entries
            .iter()
            .map(|line| line.rsplit(' ').next().expect("tail"))
            .collect::<Vec<_>>();
        assert!(tails.iter().all(|tail| *tail == "0"), "{tails:?}");
        (header, telemetry, entries)
    }

    fn shift_entry_tails(entries: &[String]) -> Vec<String> {
        entries
            .iter()
            .map(|entry| {
                let (body, tail) = entry.rsplit_once(' ').expect("tail");
                format!("{body} {tail}x")
            })
            .collect()
    }

    fn bundle_from_record(record: &str) -> Datum {
        let text = format!("#(world/linux-native-v1 (journal [{record}]))");
        crate::deliver::parse_datum(&text).expect("bundle")
    }

    fn journal_datum(header: &str, telemetry: &str, entries: &[String]) -> String {
        assert!(!header.contains('"') && !telemetry.contains('"'));
        assert!(!entries.is_empty());
        let rendered = entries
            .iter()
            .map(|entry| {
                assert!(entry.starts_with("entry "), "{entry}");
                assert!(!entry.contains('"') && !entry.contains('\\'), "{entry}");
                format!("\"{entry}\"")
            })
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "#(world/journal-export-v1 (entries [{rendered}]) (header \"{header}\") (telemetry \"{telemetry}\"))"
        )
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
        let replay = replay_export();
        let (header, telemetry, entries) = export_parts(&replay);
        let journal = journal_datum(&header, &telemetry, &entries);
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
{journal}
"
        )
    }

    fn quoted(record: &str, name: &str) -> String {
        let key = format!("({name} \"");
        let start = record.find(&key).expect(name) + key.len();
        let end = record[start..].find('"').expect("close");
        record[start..start + end].to_owned()
    }
}
