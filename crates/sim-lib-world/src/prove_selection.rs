// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 1 binding read from a native succession bundle.
//!
//! The bundle's succession rows must agree exactly on one selection and
//! one different begin line. Blank text does not count. The world version
//! must be this crate's compiled version. Begin may contain one package
//! entry for this crate. Components split on the exact delimiter `; `.
//! A semicolon that is not followed by a space is not a boundary, and
//! that begin binds nothing. A component counts when the tokens package
//! and this crate's name are adjacent under whitespace splitting. ASCII
//! case is ignored for that recognition only. The counted component is taken
//! from the original bytes and compared with the line formed from the
//! compiled name and version. A second counted component, a missing
//! field, a disagreement, a different byte, or a different version binds
//! nothing. A closure field that matches the compiled semantic closure
//! also admits claim 2. Succeed retains that compiled closure when the
//! caller supplies no closure rows. A different closure, or a succession
//! with no closure field, leaves claim 2 unproved and does not change claim 1. Two land records admit claim 3
//! when the second observed the first postimage with no further write
//! and the land owner retained both heads. Any other land pair leaves
//! claim 3 unproved. A second delivery admits
//! claim 4 when its change and publication match the succession change
//! id under the delivery receipt law. Any other delivery leaves claim 4
//! unproved. The land pair does not admit claim 4. One protected-use
//! record admits claim 5 when its producer, issuer, grant, purpose,
//! installed use, and shape match the compiled protected law for the
//! succession project and change. Any other record leaves claim 5
//! unproved. The delivery receipt does not admit claim 5. The stage
//! proof the owner recorded for this occurrence admits claim 6 when its
//! numbers match the compiled stage law. A stage row in the log does not
//! admit claim 6. Two converge records and two deliver records admit
//! claim 7 when the second pass matches the compiled zero-work law and
//! this occurrence's retained succession contains each rendered row. The
//! stage observation does not admit claim 7. Two recover records admit
//! claim 9 when the pair matches the compiled recovery law and this
//! occurrence's retained succession contains each rendered row. The
//! second pass does not admit claim 9. Two fresh records admit claim 10
//! when both match the compiled fresh law for the succession change and
//! project. The recovery pair does not admit claim 10. The succession
//! counters admit claim 11 when they match the compiled quiet law. The
//! fresh pair does not admit claim 11. The first store counts admit
//! claim 12 when they match the compiled image law. The quiet counters
//! do not admit claim 12. The closed native profile admits claim 13
//! when linux and closed match the compiled profile law. The image
//! counts do not admit claim 13. The host counters admit claim 14 when
//! effects, subprocesses, and resident match the compiled host law. The
//! profile line does not admit claim 14. The seal count admits claim 15
//! when it matches the compiled seal law. The host line does not admit
//! claim 15.

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim;

/// Selection, begin, source digest, and the claim-1 admission.
pub(super) struct BoundSelection {
    /// Full change text retained on every succession row.
    pub selection: String,
    /// Single-line export retained on every succession row.
    pub begin: String,
    /// SHA-256 of the compiled package line.
    pub digest: String,
    /// Claim admissions. Claim 1 is first. Claim 2 follows only when the
    /// retained closure matches the compiled closure. Claim 3 follows only
    /// when the land owner retained both heads and the pair is the terminal
    /// custody observation. Claim 4
    /// follows only when the second delivery is the receipt for the
    /// succession change id. Claim 5 follows only when the protected-use
    /// record matches the compiled law for that succession subject. Claim 6
    /// follows only when the recorded stage observation matches the compiled
    /// stage law for this occurrence. Claim 7 follows only when the second
    /// pass matches the compiled zero-work law and the retained succession
    /// contains each rendered row. Claim 9 follows only when the recovery
    /// pair matches the compiled recovery law and the retained succession
    /// contains each rendered row. Claim 10 follows only when the fresh
    /// pair matches the compiled fresh law
    /// for the succession change and project. Claim 11 follows only when
    /// the succession counters match the compiled quiet law. Claim 12
    /// follows only when the first store counts match the compiled image
    /// law. Claim 13 follows only when linux and closed match the
    /// compiled profile law. Claim 14 follows only when effects,
    /// subprocesses, and resident match the compiled host law. Claim 15
    /// follows only when the seal count matches the compiled seal law.
    /// Claim 16 follows only when the succession record marks match the
    /// compiled warm law.
    pub admissions: Vec<ClaimAdmission>,
    /// Catalog that admitted that evidence.
    pub checks: CheckerCatalog,
}

/// Binds claim 1 from `bundle` for `occurrence`, or returns nothing.
///
/// Trimming detects a blank field. Row agreement uses the original bytes.
/// Components split on the exact delimiter `; `. A semicolon that is not
/// followed by a space binds nothing. Exactly one component whose
/// whitespace tokens contain package immediately followed by this crate's
/// name is kept. That component is compared byte for byte. A second such
/// component binds nothing before that comparison.
pub(super) fn bind(bundle: &Datum, occurrence: &str) -> Option<BoundSelection> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let version = string_field(fields, "world-version")?;
    if version != env!("CARGO_PKG_VERSION") {
        return None;
    }
    let rows = succession_rows(fields)?;
    let selection = rows[0].selection.as_str();
    let begin = rows[0].begin.as_str();
    if selection.trim().is_empty() || begin.trim().is_empty() || selection == begin {
        return None;
    }
    let begin_project = project_of_begin(begin);
    if begin_project.is_empty()
        || project_of_selection(selection) != Some(begin_project)
        || !rows.iter().all(|row| {
            row.origin == "registry"
                && row.selection == selection
                && row.begin == begin
                && row.project == begin_project
        })
    {
        return None;
    }
    let installed = release_claim::admit(occurrence, bundle).ok()?;
    let (admissions, checks) =
        super::prove_closure::extend(installed.admission, installed.checks, bundle, occurrence);
    let (admissions, checks) = super::prove_custody::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) =
        super::prove_delivery::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) =
        super::prove_protected::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) =
        super::prove_observation::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_second::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_recover::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_fresh::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_quiet::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_image::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_profile::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_host::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_seal::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_warm::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_journal::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_replay::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) =
        super::prove_preserve::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_stop::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_refusal::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_cold::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_review::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_subject::extend(admissions, checks, bundle, occurrence);
    let (admissions, checks) = super::prove_change::extend(admissions, checks, bundle, occurrence);
    Some(BoundSelection {
        selection: selection.to_owned(),
        begin: begin.to_owned(),
        digest: sha256_hex(release_claim::compiled_package_line().as_bytes()),
        admissions,
        checks,
    })
}

struct Row {
    selection: String,
    begin: String,
    origin: String,
    project: String,
}

fn succession_rows(fields: &[(Symbol, Datum)]) -> Option<Vec<Row>> {
    let Datum::Vector(records) = field(fields, "succession")? else {
        return None;
    };
    let mut rows = Vec::new();
    for record in records {
        let Some(row_fields) = node_fields(record, "world/succession-v1") else {
            continue;
        };
        rows.push(Row {
            selection: string_field(row_fields, "selection")?,
            begin: string_field(row_fields, "begin")?,
            origin: string_field(row_fields, "origin")?,
            project: string_field(row_fields, "project")?,
        });
    }
    if rows.is_empty() { None } else { Some(rows) }
}

fn project_of_selection(selection: &str) -> Option<&str> {
    let project = selection.split_whitespace().nth(1)?;
    if project.is_empty() {
        None
    } else {
        Some(project)
    }
}

fn project_of_begin(begin: &str) -> &str {
    begin
        .split("; ")
        .next()
        .and_then(|part| part.strip_prefix("project "))
        .unwrap_or("")
}

#[cfg(test)]
fn retained_package_line(begin: &str) -> Option<String> {
    release_claim::retained_package_line(begin)
}

#[cfg(test)]
fn compiled_package_line() -> String {
    release_claim::compiled_package_line()
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
    use sim_kernel::Datum;

    use super::super::ProveCommandLib;
    use crate::evidence::release_claim;
    use crate::stage_one;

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

    fn succession_line(version: &str) -> String {
        let record = crate::succeed::run(&export_at(version), change_line()).expect("succession");
        let rendered = crate::command::render(&record);
        assert!(rendered.contains("(selection \""), "{rendered}");
        assert!(
            rendered.contains(&format!("package sim-lib-world {version} registry")),
            "{rendered}"
        );
        rendered
    }

    fn log_with(version: &str, succession: &str) -> String {
        format!(
            "WORLD_VERSION {version}\n{succession}\n#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (realization \"native\") (resident true) (subprocesses 0))\n"
        )
    }

    fn document(log: &str) -> String {
        format!("sim-world-completion-evidence-v1\nsuccession\n{log}.\nedge 1 2\n")
    }

    fn complete(document: &str) -> Datum {
        ProveCommandLib::new()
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

    fn with_bond(log: &str) -> Datum {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        stage_one::set_stage_observation_root(Some(root.clone()));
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

    #[test]
    fn a_package_line_retains_the_compiled_closure_and_clears_claim_2() {
        let version = env!("CARGO_PKG_VERSION");
        let rendered = succession_line(version);
        assert!(rendered.contains("(closure \""), "{}", rendered.len());
        let carried = with_bond(&log_with(version, &rendered));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 1 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 1 selection-begin"), "{missing}");
        assert!(!missing.contains("claim 1 source-digest"), "{missing}");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 3 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_succession_without_a_closure_field_leaves_claim_2() {
        let version = env!("CARGO_PKG_VERSION");
        let rendered = succession_line(version);
        let start = rendered.find("(closure \"").expect("closure");
        let end = rendered[start..].find(") ").expect("field end");
        let stripped = format!("{}{}", &rendered[..start], &rendered[start + end + 2..]);
        assert!(!stripped.contains("(closure \""), "{stripped}");
        let carried = with_bond(&log_with(version, &stripped));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 1 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 2 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn the_compiled_closure_clears_claim_2_and_leaves_claim_3() {
        let version = env!("CARGO_PKG_VERSION");
        let rows = super::super::prove_closure::export_rows().expect("closure rows");
        let export = format!("{}{rows}", export_at(version));
        let rendered = succession_from(&export);
        assert!(rendered.contains("(closure \""), "{}", rendered.len());
        let carried = with_bond(&log_with(version, &rendered));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 1 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 1 selection-begin"), "{missing}");
        assert!(!missing.contains("claim 1 source-digest"), "{missing}");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 3 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_terminal_land_pair_clears_claim_3_and_leaves_claim_4() {
        let version = env!("CARGO_PKG_VERSION");
        let rows = super::super::prove_closure::export_rows().expect("closure rows");
        let export = format!("{}{rows}", export_at(version));
        let carried = with_bond(&with_land(&log_with(version, &succession_from(&export)), 0));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 3 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 4 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_second_land_write_leaves_claim_3_unproved() {
        let version = env!("CARGO_PKG_VERSION");
        let rows = super::super::prove_closure::export_rows().expect("closure rows");
        let export = format!("{}{rows}", export_at(version));
        let carried = with_bond(&with_land(&log_with(version, &succession_from(&export)), 1));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 3 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    fn with_land(log: &str, second_writes: u64) -> String {
        let (header, rest) = log.split_once('\n').expect("header");
        format!("{header}\n{}{rest}", land_pair(second_writes))
    }

    fn land_pair(second_writes: u64) -> String {
        let hash = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
        let head = "e178aeacff702e626af81f3e92f9bd7facd17b2a";
        format!(
            "\
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"already-landed\") (writes {second_writes}))
"
        )
    }

    #[test]
    fn a_changed_closure_version_leaves_claim_2_unproved() {
        let version = env!("CARGO_PKG_VERSION");
        let rows = super::super::prove_closure::export_rows().expect("closure rows");
        let mut lines = rows.lines();
        let first = lines.next().expect("row");
        let mut parts = first.split_whitespace();
        assert_eq!(parts.next(), Some("closure"));
        let name = parts.next().expect("name");
        let row_version = parts.next().expect("version");
        let origin = parts.next().expect("origin");
        let mut broken = row_version.to_owned();
        let last = broken.pop().expect("digit");
        broken.push(if last == '0' { '1' } else { '0' });
        let mut export = export_at(version);
        export.push_str(&format!("closure {name} {broken} {origin}\n"));
        export.push_str(&lines.collect::<Vec<_>>().join("\n"));
        export.push('\n');
        let carried = with_bond(&log_with(version, &succession_from(&export)));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 1 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 2 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    fn succession_from(export: &str) -> String {
        let record = crate::succeed::run(export, change_line()).expect("succession");
        crate::command::render(&record)
    }

    #[test]
    fn a_different_package_version_leaves_claim_1_unproved() {
        let carried = with_bond(&log_with("0.1.36", &succession_line("0.1.36")));
        let missing = field(&carried, "missing");
        assert!(missing.contains("claim 1 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_row_without_selection_leaves_claim_1_unproved() {
        let version = env!("CARGO_PKG_VERSION");
        let line = "#(world/succession-v1 (change \"pin-release-commit\") (origin \"registry\") (project \"bramble\"))";
        let carried = with_bond(&log_with(version, line));
        let missing = field(&carried, "missing");
        assert!(missing.contains("claim 1 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_trailing_byte_on_begin_leaves_claim_1_unproved() {
        let version = env!("CARGO_PKG_VERSION");
        let begin =
            format!("project bramble; linux native; package sim-lib-world {version} registry ");
        let line = format!(
            "#(world/succession-v1 (begin \"{begin}\") (origin \"registry\") (project \"bramble\") (selection \"pin-release-commit bramble provider/shade observed shade-next\"))"
        );
        let carried = with_bond(&log_with(version, &line));
        let missing = field(&carried, "missing");
        assert!(missing.contains("claim 1 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_shifted_semicolon_space_does_not_bind_claim_1() {
        let version = env!("CARGO_PKG_VERSION");
        let begin = format!(
            "project bramble; linux native ;package sim-lib-world 0.0.0 registry; package sim-lib-world {version} registry"
        );
        assert!(super::retained_package_line(&begin).is_none());
        let log = format!(
            "WORLD_VERSION {version}\n#(world/succession-v1 (begin \"{begin}\") (origin \"registry\") (project \"bramble\") (selection \"pin-release-commit bramble provider/shade observed shade-next\"))\n"
        );
        let bundle = crate::completion::native_bundle_from_log(&log).expect("bundle");
        assert!(super::bind(&bundle, "occurrence-test").is_none());
    }

    #[test]
    fn a_leading_space_before_an_earlier_package_token_returns_no_line() {
        let version = env!("CARGO_PKG_VERSION");
        let begin = format!(
            "project bramble; linux native;  package sim-lib-world 0.0.0 registry; package sim-lib-world {version} registry"
        );
        assert!(super::retained_package_line(&begin).is_none());
    }

    #[test]
    fn a_tab_after_an_earlier_crate_name_returns_no_line() {
        let version = env!("CARGO_PKG_VERSION");
        let begin = format!(
            "project bramble; linux native; package sim-lib-world\t0.0.0 registry; package sim-lib-world {version} registry"
        );
        assert!(super::retained_package_line(&begin).is_none());
    }

    #[test]
    fn a_package_line_bundle_admits_claim_1_without_caller_bytes() {
        let version = env!("CARGO_PKG_VERSION");
        let begin =
            format!("project bramble; linux native; package sim-lib-world {version} registry");
        let log = format!(
            "WORLD_VERSION {version}\n#(world/succession-v1 (begin \"{begin}\") (origin \"registry\") (project \"bramble\") (selection \"pin-release-commit bramble provider/shade observed shade-next\"))\n"
        );
        let bundle = crate::completion::native_bundle_from_log(&log).expect("bundle");
        let bound = release_claim::admit("occurrence-test", &bundle).expect("admit");
        assert_eq!(bound.admission.claim, 1);
        let wrong =
            "project bramble; linux native; package sim-lib-world 0.0.0 registry".to_string();
        let log = format!(
            "WORLD_VERSION {version}\n#(world/succession-v1 (begin \"{wrong}\") (origin \"registry\") (project \"bramble\") (selection \"pin-release-commit bramble provider/shade observed shade-next\"))\n"
        );
        let bundle = crate::completion::native_bundle_from_log(&log).expect("bundle");
        assert!(release_claim::admit("occurrence-test", &bundle).is_err());
    }

    #[test]
    fn a_single_exact_package_component_is_the_compiled_line() {
        let version = env!("CARGO_PKG_VERSION");
        let begin =
            format!("project bramble; linux native; package sim-lib-world {version} registry");
        let retained = super::retained_package_line(&begin).expect("line");
        assert_eq!(retained, super::compiled_package_line());
    }

    #[test]
    fn a_trailing_byte_before_the_compiled_package_entry_leaves_claim_1_unproved() {
        let version = env!("CARGO_PKG_VERSION");
        let begin = format!(
            "project bramble; linux native; package sim-lib-world 0.0.0 registry ; package sim-lib-world {version} registry"
        );
        let line = format!(
            "#(world/succession-v1 (begin \"{begin}\") (origin \"registry\") (project \"bramble\") (selection \"pin-release-commit bramble provider/shade observed shade-next\"))"
        );
        let carried = with_bond(&log_with(version, &line));
        let missing = field(&carried, "missing");
        assert!(missing.contains("claim 1 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_leading_space_on_an_earlier_package_entry_leaves_claim_1_unproved() {
        let version = env!("CARGO_PKG_VERSION");
        let begin = format!(
            "project bramble; linux native;  package sim-lib-world 0.0.0 registry; package sim-lib-world {version} registry"
        );
        let line = format!(
            "#(world/succession-v1 (begin \"{begin}\") (origin \"registry\") (project \"bramble\") (selection \"pin-release-commit bramble provider/shade observed shade-next\"))"
        );
        let carried = with_bond(&log_with(version, &line));
        let missing = field(&carried, "missing");
        assert!(missing.contains("claim 1 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_tab_after_the_crate_name_on_an_earlier_entry_leaves_claim_1_unproved() {
        let version = env!("CARGO_PKG_VERSION");
        let begin = format!(
            "project bramble; linux native; package sim-lib-world\t0.0.0 registry; package sim-lib-world {version} registry"
        );
        let line = format!(
            "#(world/succession-v1 (begin \"{begin}\") (origin \"registry\") (project \"bramble\") (selection \"pin-release-commit bramble provider/shade observed shade-next\"))"
        );
        let carried = with_bond(&log_with(version, &line));
        let missing = field(&carried, "missing");
        assert!(missing.contains("claim 1 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn equal_selection_and_begin_leave_claim_1_unproved() {
        let version = env!("CARGO_PKG_VERSION");
        let begin =
            format!("project bramble; linux native; package sim-lib-world {version} registry");
        let line = format!(
            "#(world/succession-v1 (begin \"{begin}\") (origin \"registry\") (project \"bramble\") (selection \"{begin}\"))"
        );
        let carried = with_bond(&log_with(version, &line));
        let missing = field(&carried, "missing");
        assert!(missing.contains("claim 1 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }
}
