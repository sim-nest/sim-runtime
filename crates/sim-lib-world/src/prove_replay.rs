// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 18 binding for the journal replay record.
//!
//! The expected line is the compiled replay law. The retained line is the
//! case, reason, head, corrupt flag, and record count on each replay
//! record. Every replay row must be `world/journal-replay-v1` and every
//! row must produce the same line. A gap, a disagreement, or a different
//! byte leaves claim 18 unproved. This module does not read the journal
//! export, the warm marks, the seal count, the host counters, the profile
//! tokens, the image counts, the quiet counters, the fresh line, the
//! recovery record, the second-pass line, the stage observation, a stage
//! log line, the protected-use line, the delivery line, the land pair, the
//! closure, or the package line. It does not admit claims 19 through 25
//! and it does not clear `claim 20 support-9`.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::{Datum, Symbol};

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::replay_claim;

/// Claim admissions after claim 18 has been considered.
///
/// Earlier admissions stay in order. Claim 18 is appended only when the
/// replay record matches the compiled replay law.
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
    let Ok(bound) = replay_claim::admit(occurrence, retained.as_bytes(), expected.as_bytes())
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
    let Datum::Vector(rows) = field(fields, "replay")? else {
        return None;
    };
    if rows.is_empty() {
        return None;
    }
    let mut retained = None;
    for record in rows {
        let row = node_fields(record, "world/journal-replay-v1")?;
        let line = observed_line(row)?;
        if retained.as_ref().is_some_and(|kept| kept != &line) {
            return None;
        }
        retained = Some(line);
    }
    Some((retained?, law_line()))
}

fn law_line() -> String {
    "replay reopened matched refused records 2".to_owned()
}

fn observed_line(row: &[(Symbol, Datum)]) -> Option<String> {
    let case = string_field(row, "case")?;
    let reason = string_field(row, "reason")?;
    let head = string_field(row, "head")?;
    let corrupt = string_field(row, "corrupt")?;
    let records = count_text(row, "records")?;
    if !plain_token(&case) || !plain_token(&reason) || !plain_token(&head) || !plain_token(&corrupt)
    {
        return None;
    }
    Some(format!(
        "{case} {reason} {head} {corrupt} records {records}"
    ))
}

fn plain_token(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b';')
}

fn count_text(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name)? {
        Datum::Number(value) => {
            let token = value.canonical.as_str();
            if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            Some(token.to_owned())
        }
        _ => None,
    }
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
    use super::{extend, law_line, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::stage_one;
    use sim_kernel::Datum;

    #[test]
    fn a_replay_record_admits_claim_18() {
        let (case, reason, head, corrupt, records) = replay_parts();
        let row = replay_datum(&case, &reason, &head, &corrupt, &records);
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("replay");
        assert_eq!(retained, expected);
        assert_eq!(retained, law_line());
        assert_eq!(retained, "replay reopened matched refused records 2");
        assert!(!retained.contains("telemetry"), "{retained}");
        assert!(!retained.contains("effects"), "{retained}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 18);
    }

    #[test]
    fn host_counters_on_the_replay_row_do_not_change_claim_18() {
        let (case, reason, head, corrupt, records) = replay_parts();
        let row = format!(
            "#(world/journal-replay-v1 (case \"{case}\") (corrupt \"{corrupt}\") (effects 9) (head \"{head}\") (reason \"{reason}\") (records {records}) (resident false) (subprocesses 4))"
        );
        let text = format!("WORLD_VERSION 0.1.37\n{row}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("replay");
        assert_eq!(retained, expected);
        assert!(!retained.contains("effects"), "{retained}");
    }

    #[test]
    fn a_one_byte_replay_change_admits_nothing() {
        let (case, reason, head, corrupt, records) = replay_parts();
        let cases = [
            (
                format!("{case}x"),
                reason.clone(),
                head.clone(),
                corrupt.clone(),
                records.clone(),
            ),
            (
                case.clone(),
                format!("{reason}x"),
                head.clone(),
                corrupt.clone(),
                records.clone(),
            ),
            (
                case.clone(),
                reason.clone(),
                format!("{head}x"),
                corrupt.clone(),
                records.clone(),
            ),
            (
                case.clone(),
                reason.clone(),
                head.clone(),
                format!("{corrupt}x"),
                records.clone(),
            ),
            (case, reason, head, corrupt, format!("{records}0")),
        ];
        for (case, reason, head, corrupt, records) in cases {
            let row = replay_datum(&case, &reason, &head, &corrupt, &records);
            let text = format!("WORLD_VERSION 0.1.37\n{row}\n");
            let bundle = native_bundle_from_log(&text).expect("bundle");
            let (retained, expected) = scope_lines(&bundle).expect("replay");
            assert_ne!(retained, expected, "{retained}");
            assert!(admissions_empty(&bundle));
        }
    }

    #[test]
    fn a_replay_disagreement_admits_nothing() {
        let (case, reason, head, corrupt, records) = replay_parts();
        let changed = format!("{reason}x");
        let text = format!(
            "WORLD_VERSION 0.1.37\n{}\n{}\n",
            replay_datum(&case, &reason, &head, &corrupt, &records),
            replay_datum(&case, &changed, &head, &corrupt, &records)
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_string_record_count_admits_nothing() {
        let (case, reason, head, corrupt, records) = replay_parts();
        let text = format!(
            "WORLD_VERSION 0.1.37\n#(world/journal-replay-v1 (case \"{case}\") (corrupt \"{corrupt}\") (head \"{head}\") (reason \"{reason}\") (records \"{records}\"))\n"
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_journal_export_without_a_replay_record_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/journal-export-v1 (header \"journal-export-v1\") (telemetry \"side-channel\") (tail \"0\"))
#(world/succession-v1 (record \"warm false; fixture-change false\") (seal 2))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_replay_record_clears_claim_18_and_leaves_claim_19() {
        let carried = with_owner(&owner_log());
        let missing = field_text(&carried, "missing");
        for claim in 2..=18 {
            let label = format!("claim {claim} claim-unproved");
            assert!(!missing.contains(&label), "{missing}");
        }
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(missing.contains("claim 19 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 21 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 18 claim-unproved"), "{missing}");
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

    fn replay_parts() -> (String, String, String, String, String) {
        crate::journal::clear_export();
        let record = crate::journal::run("replay").expect("replay");
        let Datum::Node { tag, fields } = &record else {
            panic!("replay record");
        };
        assert_eq!(tag.as_qualified_str(), "world/journal-replay-v1");
        let case = text_field(fields, "case");
        let reason = text_field(fields, "reason");
        let head = text_field(fields, "head");
        let corrupt = text_field(fields, "corrupt");
        let records = number_field(fields, "records");
        assert!(records.bytes().all(|byte| byte.is_ascii_digit()));
        (case, reason, head, corrupt, records)
    }

    fn text_field(fields: &[(sim_kernel::Symbol, Datum)], name: &str) -> String {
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

    fn number_field(fields: &[(sim_kernel::Symbol, Datum)], name: &str) -> String {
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

    fn replay_datum(case: &str, reason: &str, head: &str, corrupt: &str, records: &str) -> String {
        assert!(
            !case.contains('"')
                && !reason.contains('"')
                && !head.contains('"')
                && !corrupt.contains('"')
                && records.bytes().all(|byte| byte.is_ascii_digit())
        );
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
        let mut tails = Vec::new();
        for line in export.lines() {
            if let Some(rest) = line.strip_prefix("entry ") {
                tails.push(rest.rsplit(' ').next().expect("tail").to_owned());
            }
        }
        assert!(!tails.is_empty(), "{export}");
        assert!(tails.iter().all(|tail| tail == &tails[0]), "{tails:?}");
        let tail = &tails[0];
        format!(
            "#(world/journal-export-v1 (header \"{header}\") (telemetry \"{telemetry}\") (tail \"{tail}\"))"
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
        let (case, reason, replay_head, corrupt, records) = replay_parts();
        let replay = replay_datum(&case, &reason, &replay_head, &corrupt, &records);
        let journal = journal_datum();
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
{replay}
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
