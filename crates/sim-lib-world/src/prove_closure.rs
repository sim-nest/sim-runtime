// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 2 binding for the compiled source and dependency closure.
//!
//! The compiled identity is read from this binary's captured inputs. A
//! member counts only when the compiling domain marked it inside the
//! closure. The retained identity is the succession closure field. Succeed
//! writes the compiled closure there when the caller retains no rows.
//! Both sides are `package name version origin` rows, sorted and joined by
//! `; `. Checksums, source urls, and paths are not part of either side.
//! A missing field, a disagreement, or a different byte leaves claim 2
//! unproved and leaves claim 1 as it was.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;
#[cfg(test)]
use sim_kernel::Symbol;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::closure_claim;

/// Claim admissions after claim 2 has been considered.
///
/// Claim 1 stays the first admission. Claim 2 is appended only when the
/// retained closure matches the compiled closure.
pub(super) fn extend(
    admission: ClaimAdmission,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let mut admissions = vec![admission];
    let Ok(bound) = closure_claim::admit(occurrence, bundle) else {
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

/// Export rows the caller tests retain for the compiled closure.
#[cfg(test)]
pub(super) fn export_rows() -> Option<String> {
    let text = closure_claim::compiled_closure()?;
    let mut out = String::new();
    for row in text.split("; ") {
        let mut parts = row.split_whitespace();
        if parts.next() != Some("package") {
            return None;
        }
        let name = parts.next()?;
        let version = parts.next()?;
        let origin = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        out.push_str("closure ");
        out.push_str(name);
        out.push(' ');
        out.push_str(version);
        out.push(' ');
        out.push_str(origin);
        out.push('\n');
    }
    if out.is_empty() { None } else { Some(out) }
}

#[cfg(test)]
fn compiled_closure() -> Option<String> {
    closure_claim::compiled_closure()
}

#[cfg(test)]
fn semantic_closure(inputs: &str) -> Option<String> {
    closure_claim::semantic_closure(inputs)
}

#[cfg(test)]
fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    closure_claim::node_fields(record, tag)
}

#[cfg(test)]
fn string_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    closure_claim::string_field(fields, name)
}

#[cfg(test)]
mod tests {
    use super::{closure_claim, compiled_closure, export_rows, semantic_closure};
    use sim_kernel::Datum;

    #[test]
    fn matching_closure_bytes_admit_claim_2() {
        let text = compiled_closure().expect("closure");
        let bundle = closure_bundle(&text);
        let bound = closure_claim::admit("occurrence-test", &bundle).expect("admit");
        assert_eq!(bound.admission.claim, 2);
        let package = format!(
            "package {} {} registry",
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION")
        );
        assert!(closure_claim::admit("occurrence-test", &closure_bundle(&package)).is_err());
        let mut changed = text.clone();
        changed.push(' ');
        assert!(closure_claim::admit("occurrence-test", &closure_bundle(&changed)).is_err());
    }

    fn closure_bundle(closure: &str) -> Datum {
        assert!(
            !closure.contains('"') && !closure.contains('\n'),
            "{closure}"
        );
        let text =
            format!("WORLD_VERSION 0.1.37\n#(world/succession-v1 (closure \"{closure}\"))\n");
        crate::completion::native_bundle_from_log(&text).expect("bundle")
    }

    #[test]
    fn the_compiled_closure_drops_physical_byte_ids() {
        let inputs = crate::seal::captured_inputs();
        let identity = semantic_closure(inputs).expect("closure");
        assert!(identity.contains("package sim-lib-world "));
        assert!(!identity.contains("registry+https"));
        let mut flipped = String::new();
        let mut changed = false;
        for line in inputs.lines() {
            if !changed && let Some(updated) = flip_checksum(line) {
                flipped.push_str(&updated);
                changed = true;
            } else {
                flipped.push_str(line);
            }
            flipped.push('\n');
        }
        assert!(changed, "captured inputs have a checksum");
        assert_eq!(
            semantic_closure(&flipped).as_deref(),
            Some(identity.as_str())
        );
    }

    #[test]
    fn build_metadata_stays_in_the_retained_closure() {
        let version = env!("CARGO_PKG_VERSION");
        let export = format!(
            "\
export world/succession-export-v1
package sim-lib-world {version} registry
linux native
project bramble
input provider/widget observed widget-body
closure demo-crate 1.2.3+meta.1 registry
"
        );
        let record = crate::succeed::run(
            &export,
            "pin-release-commit bramble provider/shade observed shade-next",
        )
        .expect("succession");
        let fields = super::node_fields(&record, "world/succession-v1").expect("row");
        assert_eq!(
            super::string_field(fields, "closure").as_deref(),
            Some("package demo-crate 1.2.3+meta.1 registry")
        );
    }

    #[test]
    fn a_leading_plus_is_not_a_closure_version() {
        let version = env!("CARGO_PKG_VERSION");
        let export = format!(
            "\
export world/succession-export-v1
package sim-lib-world {version} registry
linux native
project bramble
input provider/widget observed widget-body
closure demo-crate +1.2.3 registry
"
        );
        let record = crate::succeed::run(
            &export,
            "pin-release-commit bramble provider/shade observed shade-next",
        )
        .expect("gap");
        let fields = super::node_fields(&record, "world/succession-gap-v1").expect("gap");
        assert_eq!(
            super::string_field(fields, "reason").as_deref(),
            Some("bad-record")
        );
    }

    #[test]
    fn export_rows_round_trip_the_compiled_closure() {
        let rows = export_rows().expect("rows");
        let mut rebuilt = Vec::new();
        for line in rows.lines() {
            let mut parts = line.split_whitespace();
            assert_eq!(parts.next(), Some("closure"));
            let name = parts.next().expect("name");
            let version = parts.next().expect("version");
            let origin = parts.next().expect("origin");
            assert!(parts.next().is_none());
            rebuilt.push(format!("package {name} {version} {origin}"));
        }
        rebuilt.sort();
        let identity = compiled_closure().expect("compiled");
        assert_eq!(rebuilt.join("; "), identity);
        let version = env!("CARGO_PKG_VERSION");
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
        let fields = super::node_fields(&record, "world/succession-v1").expect("row");
        assert_eq!(
            super::string_field(fields, "closure").as_deref(),
            Some(identity.as_str())
        );
    }

    fn flip_checksum(line: &str) -> Option<String> {
        let mut parts: Vec<String> = line.split(' ').map(str::to_owned).collect();
        if parts.first().map(String::as_str) != Some("member")
            || parts.len() < 9
            || parts[6].len() != 64
        {
            return None;
        }
        let last = parts[6].pop()?;
        parts[6].push(if last == '0' { '1' } else { '0' });
        Some(parts.join(" "))
    }
}
