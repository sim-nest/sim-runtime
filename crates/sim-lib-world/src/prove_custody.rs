// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 3 binding for terminal checkout custody.
//!
//! The expected line is the first land observation's postimage with write
//! count 0 and reason `already-landed`. The retained line is the second
//! observation. The first observation must have written once. A missing
//! pair or a different byte leaves claim 3 unproved and does not change
//! claims 1 or 2.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::{Datum, Symbol};

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::custody_claim;

/// Claim admissions after claim 3 has been considered.
///
/// Earlier admissions stay in order. Claim 3 is appended only when the
/// land pair is the terminal custody observation.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Some((retained, expected)) = custody_lines(bundle) else {
        return (admissions, checks);
    };
    if retained.as_bytes() != expected.as_bytes() {
        return (admissions, checks);
    }
    let Ok(bound) = custody_claim::admit(occurrence, retained.as_bytes(), expected.as_bytes())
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

fn custody_lines(bundle: &Datum) -> Option<(String, String)> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let Datum::Vector(records) = field(fields, "land")? else {
        return None;
    };
    if records.len() != 2 {
        return None;
    }
    let first = node_fields(&records[0], "world/land-checkout-v1")?;
    let second = node_fields(&records[1], "world/land-checkout-v1")?;
    let first_postimage = string_field(first, "postimage-sha256")?;
    let second_postimage = string_field(second, "postimage-sha256")?;
    let first_writes = number_field(first, "writes")?;
    let second_writes = number_field(second, "writes")?;
    let reason = string_field(second, "reason")?;
    if first_postimage.is_empty() || second_postimage.is_empty() {
        return None;
    }
    let expected =
        format!("postimage {first_postimage}\nfirst-writes 1\nwrites 0\nreason already-landed");
    let retained = format!(
        "postimage {second_postimage}\nfirst-writes {first_writes}\nwrites {second_writes}\nreason {reason}"
    );
    Some((retained, expected))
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
    use super::{custody_lines, extend};
    use crate::completion::{CheckerCatalog, native_bundle_from_log};

    const HASH: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
    const HEAD: &str = "e178aeacff702e626af81f3e92f9bd7facd17b2a";

    #[test]
    fn a_terminal_land_pair_admits_claim_3() {
        let bundle = bundle(0, HASH);
        let (retained, expected) = custody_lines(&bundle).expect("pair");
        assert_eq!(retained, expected);
        let (admissions, _) = extend(
            Vec::new(),
            CheckerCatalog::without_evidence(),
            &bundle,
            "occurrence-test",
        );
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].claim, 3);
    }

    #[test]
    fn a_second_write_admits_nothing() {
        let bundle = bundle(1, HASH);
        let (retained, expected) = custody_lines(&bundle).expect("pair");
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
    fn a_changed_second_postimage_does_not_match() {
        let (retained, expected) = custody_lines(&bundle(
            0,
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        ))
        .expect("pair");
        assert_ne!(retained, expected);
    }

    fn bundle(second_writes: u64, second_hash: &str) -> sim_kernel::Datum {
        let log = format!(
            "\
WORLD_VERSION 0.1.37
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{HASH}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{second_hash}\") (reason \"already-landed\") (writes {second_writes}))
"
        );
        native_bundle_from_log(&log).expect("bundle")
    }
}
