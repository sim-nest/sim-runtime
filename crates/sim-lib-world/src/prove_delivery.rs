// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 4 binding for the delivery receipt.
//!
//! The expected line is the succession change id and publication
//! `deliver/native/` plus that id. The retained line is the second
//! delivery's change and publication. Both records must be
//! `world/deliver-v1`. A gap, a missing pair, a blank field, or a
//! different byte leaves claim 4 unproved and does not change claims
//! 1, 2, or 3. This module does not read the land pair.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::{Datum, Symbol};

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::delivery_claim;

/// Claim admissions after claim 4 has been considered.
///
/// Earlier admissions stay in order. Claim 4 is appended only when the
/// second delivery is the receipt for the succession change id.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Some((retained, expected)) = delivery_lines(bundle) else {
        return (admissions, checks);
    };
    if retained.as_bytes() != expected.as_bytes() {
        return (admissions, checks);
    }
    let Ok(bound) = delivery_claim::admit(occurrence, retained.as_bytes(), expected.as_bytes())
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

fn delivery_lines(bundle: &Datum) -> Option<(String, String)> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let selected = selected_change(fields)?;
    let Datum::Vector(records) = field(fields, "deliver")? else {
        return None;
    };
    if records.len() != 2 {
        return None;
    }
    node_fields(&records[0], "world/deliver-v1")?;
    let second = node_fields(&records[1], "world/deliver-v1")?;
    let change = string_field(second, "change")?;
    let publication = string_field(second, "publication")?;
    if change.is_empty() || publication.is_empty() {
        return None;
    }
    let expected = format!("change {selected}\npublication deliver/native/{selected}");
    let retained = format!("change {change}\npublication {publication}");
    Some((retained, expected))
}

fn selected_change(fields: &[(Symbol, Datum)]) -> Option<String> {
    let Datum::Vector(rows) = field(fields, "succession")? else {
        return None;
    };
    if rows.is_empty() {
        return None;
    }
    let mut selected = None;
    for record in rows {
        let row = node_fields(record, "world/succession-v1")?;
        let id = string_field(row, "change-id")?;
        if !is_hex(&id) {
            return None;
        }
        if selected.as_ref().is_some_and(|found| found != &id) {
            return None;
        }
        selected = Some(id);
    }
    selected
}

fn is_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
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
    use super::{delivery_lines, extend};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};
    use crate::stage_one;
    use sim_kernel::Datum;

    const ID: &str = "e6fd7b2628f1ec1fdc643e42ce0b43cfa29426a3debfdf67aa4222c46f8d02ce";
    const OTHER: &str = "e6fd7b2628f1ec1fdc643e42ce0b43cfa29426a3debfdf67aa4222c46f8d02c0";

    #[test]
    fn a_matching_second_delivery_admits_claim_4() {
        let bundle = bundle(ID, &format!("deliver/native/{ID}"));
        let (retained, expected) = delivery_lines(&bundle).expect("pair");
        assert_eq!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 4);
    }

    #[test]
    fn a_replaced_publication_admits_nothing() {
        let bundle = bundle(ID, &format!("deliver/native/{OTHER}"));
        let (retained, expected) = delivery_lines(&bundle).expect("pair");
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
    fn a_first_delivery_admits_nothing() {
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change-id \"{ID}\"))
#(world/deliver-v1 (change \"{ID}\") (publication \"deliver/native/{ID}\"))
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (realization \"native\") (resident true) (subprocesses 0))
"
        );
        let bundle = native_bundle_from_log(&log).expect("bundle");
        assert!(delivery_lines(&bundle).is_none());
    }

    #[test]
    fn a_gap_then_one_delivery_admits_nothing() {
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change-id \"{ID}\"))
#(world/deliver-gap-v1 (effects 0) (realization \"native\") (reason \"catalog-unseen\") (resident true) (selector \"native-fixed\") (subprocesses 0))
#(world/deliver-v1 (change \"{ID}\") (publication \"deliver/native/{ID}\"))
"
        );
        let bundle = native_bundle_from_log(&log).expect("bundle");
        assert!(delivery_lines(&bundle).is_none());
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    #[test]
    fn a_land_pair_without_delivery_admits_nothing() {
        let hash = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
        let head = "e178aeacff702e626af81f3e92f9bd7facd17b2a";
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change-id \"{ID}\"))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"already-landed\") (writes 0))
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (realization \"native\") (resident true) (subprocesses 0))
"
        );
        let bundle = native_bundle_from_log(&log).expect("bundle");
        assert!(delivery_lines(&bundle).is_none());
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert!(admissions.is_empty());
    }

    fn bundle(change: &str, publication: &str) -> sim_kernel::Datum {
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/succession-v1 (change-id \"{ID}\"))
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
#(world/deliver-v1 (change \"{change}\") (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (publication \"{publication}\") (realization \"native\") (resident true) (subprocesses 0))
"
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

    fn change_id_of(succession: &str) -> String {
        let key = "(change-id \"";
        let start = succession.find(key).expect("change-id") + key.len();
        let end = succession[start..].find('"').expect("close");
        succession[start..start + end].to_owned()
    }

    fn delivery_log(replace_publication: bool) -> String {
        let version = env!("CARGO_PKG_VERSION");
        let rows = super::super::prove_closure::export_rows().expect("closure rows");
        let export = format!("{}{rows}", export_at(version));
        let succession = succession_from(&export);
        let id = change_id_of(&succession);
        assert_eq!(id.len(), 64, "{id}");
        let mut publication_id = id.clone();
        if replace_publication {
            let last = publication_id.pop().expect("digit");
            publication_id.push(if last == '0' { '1' } else { '0' });
        }
        let hash = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
        let head = "e178aeacff702e626af81f3e92f9bd7facd17b2a";
        format!(
            "\
WORLD_VERSION {version}
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{head}\") (postimage-sha256 \"{hash}\") (reason \"already-landed\") (writes 0))
{succession}
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
#(world/deliver-v1 (change \"{id}\") (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop true) (publication \"deliver/native/{publication_id}\") (realization \"native\") (resident true) (subprocesses 0))
"
        )
    }

    fn succession_from(export: &str) -> String {
        let record = crate::succeed::run(export, change_line()).expect("succession");
        crate::command::render(&record)
    }

    #[test]
    fn a_delivery_receipt_clears_claim_4_and_leaves_claim_5() {
        let carried = with_bond(&delivery_log(false));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 2 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 3 claim-unproved"), "{missing}");
        assert!(!missing.contains("claim 4 claim-unproved"), "{missing}");
        assert!(!missing.contains("delivery-replay:"), "{missing}");
        assert!(missing.contains("claim 5 claim-unproved"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }

    #[test]
    fn a_replaced_publication_leaves_claim_4_unproved() {
        let carried = with_bond(&delivery_log(true));
        let missing = field(&carried, "missing");
        assert!(!missing.contains("claim 3 claim-unproved"), "{missing}");
        assert!(missing.contains("claim 4 claim-unproved"), "{missing}");
        assert!(missing.contains("delivery-replay:"), "{missing}");
        assert_eq!(field(&carried, "domain"), "");
    }
}
