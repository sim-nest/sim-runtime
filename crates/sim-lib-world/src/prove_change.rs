// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Claim 25 binding for the selected change.
//!
//! The admission reads the proof frontier, the checker results, and the
//! durable original from the stage proof and the succession begin. It
//! appends claim 25 only when those bytes match the compiled law. A missing
//! stage proof or a different byte leaves the earlier admissions unchanged.
//! This module does not clear `claim 20 support-9` or `claim 21 support-10`.

use sim_conformance_evidence::RevocationStatus;
use sim_kernel::Datum;

use crate::completion::{CheckerCatalog, ClaimAdmission};
use crate::evidence::release_claim::change_claim;

/// Claim admissions after claim 25 has been considered.
pub(super) fn extend(
    mut admissions: Vec<ClaimAdmission>,
    mut checks: CheckerCatalog,
    bundle: &Datum,
    occurrence: &str,
) -> (Vec<ClaimAdmission>, CheckerCatalog) {
    let Ok(bound) = change_claim::admit(occurrence, bundle) else {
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
mod tests {
    use super::extend;
    use crate::completion::CheckerCatalog;
    use crate::evidence::release_claim::{change_proof, review_claim, subject_claim};
    use sim_kernel::{Datum, Symbol};

    #[test]
    fn compiled_tokens_match_the_law() {
        let begin = package_begin();
        let law = change_proof::law_text(&change_bundle(&begin)).expect("law");
        let rendered =
            change_proof::render_tokens(subject_hex(), author_hex(), reviewer_hex(), &begin)
                .expect("rendered");
        assert_eq!(rendered, law);
    }

    #[test]
    fn a_missing_stage_proof_admits_nothing() {
        let bundle = change_bundle(&package_begin());
        assert!(change_proof::observed_text(&bundle, "occurrence-test").is_none());
        assert!(admissions_empty(&bundle));
    }

    #[test]
    fn a_changed_subject_does_not_match_the_law() {
        let begin = package_begin();
        let law = change_proof::law_text(&change_bundle(&begin)).expect("law");
        let mut subject = subject_hex();
        let last = subject.pop().expect("digest");
        subject.push(if last == '0' { '1' } else { '0' });
        let rendered = change_proof::render_tokens(&subject, author_hex(), reviewer_hex(), &begin)
            .expect("rendered");
        assert_ne!(rendered, law);
    }

    #[test]
    fn a_changed_reviewer_does_not_match_the_law() {
        let begin = package_begin();
        let law = change_proof::law_text(&change_bundle(&begin)).expect("law");
        let mut reviewer = reviewer_hex();
        reviewer.pop();
        reviewer.push('0');
        let rendered = change_proof::render_tokens(subject_hex(), author_hex(), &reviewer, &begin)
            .expect("rendered");
        assert_ne!(rendered, law);
    }

    #[test]
    fn a_begin_without_the_package_line_has_no_law() {
        let bundle = change_bundle("linux native");
        assert!(change_proof::law_text(&bundle).is_none());
        assert!(
            change_proof::render_tokens(
                subject_hex(),
                author_hex(),
                reviewer_hex(),
                "linux native",
            )
            .is_none()
        );
        assert!(admissions_empty(&bundle));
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

    fn subject_hex() -> String {
        subject_claim::law_line()
            .expect("reviewed assay")
            .strip_prefix("subject ")
            .expect("subject")
            .to_owned()
    }

    fn author_hex() -> String {
        review_claim::law_line()
            .lines()
            .next()
            .expect("author")
            .strip_prefix("author ")
            .expect("author prefix")
            .to_owned()
    }

    fn reviewer_hex() -> String {
        review_claim::law_line()
            .lines()
            .nth(1)
            .expect("reviewer")
            .strip_prefix("reviewer ")
            .expect("reviewer prefix")
            .to_owned()
    }

    fn package_begin() -> String {
        format!(
            "project bramble; linux native; package {} {} registry",
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION"),
        )
    }

    fn change_bundle(begin: &str) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(
                Symbol::new("succession"),
                Datum::Vector(vec![Datum::Node {
                    tag: Symbol::qualified("world", "succession-v1"),
                    fields: vec![(Symbol::new("begin"), Datum::String(begin.to_owned()))],
                }]),
            )],
        }
    }
}
