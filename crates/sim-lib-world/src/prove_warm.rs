// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 16 binding for the succession warm marks.
//!
//! The expected line is the compiled warm law. The retained line is the
//! warm mark and the fixture-change mark on each succession record. Every
//! succession row must be `world/succession-v1` and every row must produce
//! the same line. A gap, a disagreement, or a different byte leaves claim
//! 16 unproved. This module does not read the seal count, the host
//! counters, the profile tokens, the image counts, the quiet counters, the
//! fresh line, the recovery record, the second-pass line, the stage
//! observation, a stage log line, the protected-use line, the delivery
//! line, the land pair, the closure, or the package line. It does not
//! admit claims 17 through 25 and it does not clear `claim 20 support-9`.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::{Datum, Symbol};

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::warm_claim;

/// Claim admissions after claim 16 has been considered.
///
/// Earlier admissions stay in order. Claim 16 is appended only when the
/// succession record marks match the compiled warm law.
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
    let Ok(bound) = warm_claim::admit(occurrence, retained.as_bytes(), expected.as_bytes()) else {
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
    "warm false\nfixture-change false".to_owned()
}

fn observed_line(row: &[(Symbol, Datum)]) -> Option<String> {
    let record = string_field(row, "record")?;
    let (warm, fixture) = marks(&record)?;
    Some(format!("warm {warm}\nfixture-change {fixture}"))
}

/// One warm token and one fixture-change token, split on `; `.
///
/// A semicolon that is not followed by a space does not separate marks.
/// A second mark of either kind returns nothing before the law comparison.
fn marks(record: &str) -> Option<(String, String)> {
    let mut warm = None;
    let mut fixture = None;
    for component in record.split("; ") {
        if let Some(token) = component.strip_prefix("warm ") {
            if warm.is_some() || !plain_token(token) {
                return None;
            }
            warm = Some(token.to_owned());
        } else if let Some(token) = component.strip_prefix("fixture-change ") {
            if fixture.is_some() || !plain_token(token) {
                return None;
            }
            fixture = Some(token.to_owned());
        }
    }
    Some((warm?, fixture?))
}

fn plain_token(token: &str) -> bool {
    !token.is_empty()
        && token
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b';')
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
    use super::{extend, scope_lines};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::stage_one;
    use sim_kernel::Datum;

    #[test]
    fn a_warm_mark_admits_claim_16() {
        let bundle = native_bundle_from_log(&warm_log("false", "false")).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("warm");
        assert_eq!(retained, expected);
        assert_eq!(expected, "warm false\nfixture-change false");
        assert!(!expected.contains("seal"), "{expected}");
        assert!(!expected.contains("linux"), "{expected}");
        assert!(!expected.contains("package"), "{expected}");
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 16);
    }

    #[test]
    fn a_failed_seal_line_still_admits_claim_16() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (record \"warm false; fixture-change false\") (seal 3))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("warm");
        assert_eq!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 16);
    }

    #[test]
    fn a_one_byte_warm_mark_admits_nothing() {
        let bundle = native_bundle_from_log(&warm_log("falsx", "false")).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("warm");
        assert_ne!(retained, expected);
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_one_byte_fixture_mark_admits_nothing() {
        let bundle = native_bundle_from_log(&warm_log("false", "falsx")).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("warm");
        assert_ne!(retained, expected);
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_mark_disagreement_admits_nothing() {
        let text = format!(
            "WORLD_VERSION 0.1.37\n{}\n{}\n",
            warm_row("false", "false"),
            warm_row("falsx", "false")
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_succession_gap_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (record \"warm false; fixture-change false\"))
#(world/succession-gap-v1 (reason \"native-uncommitted\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_semicolon_without_a_space_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (record \"warm false;fixture-change false\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_duplicate_warm_mark_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (record \"warm false; warm false; fixture-change false\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_seal_line_without_the_record_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (seal 2))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_host_line_without_the_record_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (effects 0) (resident true) (subprocesses 0))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_profile_line_without_the_record_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (closed \"linux\") (linux \"native\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_image_line_without_the_record_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (converge-first 1) (deliver-first 1) (land 1))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_quiet_line_without_the_record_admits_nothing() {
        let text = "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (converge-second 0) (deliver-second 0) (holds 0) (recovery \"match\"))
";
        let bundle = native_bundle_from_log(text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_package_line_without_the_record_admits_nothing() {
        let version = env!("CARGO_PKG_VERSION");
        let begin =
            format!("project bramble; linux native; package sim-lib-world {version} registry");
        let text = format!(
            "WORLD_VERSION {version}\n#(world/succession-v1 (begin \"{begin}\") (origin \"registry\") (project \"bramble\") (selection \"pin-release-commit bramble provider/shade observed shade-next\"))\n"
        );
        let bundle = native_bundle_from_log(&text).expect("bundle");
        assert!(scope_lines(&bundle).is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_succeed_record_matches_the_warm_law() {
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
        let rendered = crate::command::render(&record);
        assert!(rendered.starts_with("#(world/succession-v1 "), "{rendered}");
        let text = format!("WORLD_VERSION {version}\n{rendered}\n");
        let bundle = native_bundle_from_log(&text).expect("bundle");
        let (retained, expected) = scope_lines(&bundle).expect("warm");
        assert_eq!(retained, expected);
        assert_eq!(expected, "warm false\nfixture-change false");
    }

    #[test]
    fn a_warm_mark_clears_claim_16_and_leaves_claim_17() {
        let carried = with_owner(&owner_log());
        let missing = field_text(&carried, "missing");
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

    fn warm_log(warm: &str, fixture: &str) -> String {
        format!(
            "WORLD_VERSION 0.1.37\n{}\n{}",
            warm_row(warm, fixture),
            warm_row(warm, fixture)
        )
    }

    fn warm_row(warm: &str, fixture: &str) -> String {
        format!("#(world/succession-v1 (record \"warm {warm}; fixture-change {fixture}\"))")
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

    fn quoted(record: &str, name: &str) -> String {
        let key = format!("({name} \"");
        let start = record.find(&key).expect(name) + key.len();
        let end = record[start..].find('"').expect("close");
        record[start..start + end].to_owned()
    }
}
