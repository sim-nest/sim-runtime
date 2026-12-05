// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::{flag, list, number, run, tag, text};

const RETAINED_ORACLE: &str = "42060da77f1b02de5b52c1d1a512380f340e3c5cd483fb91b9717c2ad049e432";

#[test]
fn the_production_path_compares_each_frozen_variant_with_the_retained_oracle() {
    let oracle = super::super::frozen::retained_oracle_digest();
    assert_eq!(oracle, RETAINED_ORACLE);
    let provider = super::super::frozen::admitted_provider_code().expect("provider");
    assert_eq!(provider.len(), 64);
    let mut digests = Vec::new();
    for expected in crate::assay_oracle::expected() {
        let input = format!("frozen-assay-v1\n{}\n", expected.delta);
        let record = run(&input, "").unwrap_or_else(|error| panic!("{}: {error}", expected.delta));
        assert_eq!(
            tag(&record),
            "world/protected-production-v1",
            "{}",
            expected.delta
        );
        assert_eq!(text(&record, "kind"), "world/semantic-text-v1");
        assert_ne!(text(&record, "kind"), super::SOURCE_KIND);
        assert_eq!(text(&record, "oracle"), oracle);
        assert_eq!(text(&record, "provider-code"), provider);
        assert_eq!(number(&record, "revision"), expected.revision);
        assert_eq!(list(&record, "changed-facts"), owned(expected.changed));
        assert_eq!(list(&record, "affected"), owned(expected.affected));
        let conclusions = usize::try_from(number(&record, "graph-conclusions")).expect("count");
        let facts = usize::try_from(number(&record, "graph-facts")).expect("count");
        assert_eq!(conclusions, 40);
        assert_eq!(facts, 50);
        let affected = list(&record, "affected");
        let derived = (conclusions - affected.len()) * 10_000 / conclusions;
        assert_eq!(
            number(&record, "basis"),
            u64::try_from(derived).expect("basis")
        );
        assert_eq!(derived, usize::from(expected.basis));
        let explanations = list(&record, "explanations");
        assert_eq!(explanations.len(), affected.len());
        let changed_facts = list(&record, "changed-facts");
        for explanation in &explanations {
            let (conclusion, fact) = explanation.split_once(' ').expect("explanation");
            assert!(affected.iter().any(|item| item == conclusion));
            assert!(changed_facts.iter().any(|item| item == fact));
        }
        assert_eq!(flag(&record, "changed"), !expected.changed.is_empty());
        if expected.changed.is_empty() {
            assert_eq!(text(&record, "digest"), text(&record, "baseline-digest"));
        } else {
            assert_ne!(text(&record, "digest"), text(&record, "baseline-digest"));
        }
        assert_ne!(text(&record, "digest"), oracle);
        assert_eq!(text(&record, "witness"), text(&record, "digest"));
        assert_eq!(text(&record, "closure"), "verified");
        assert_eq!(number(&record, "performer-calls"), 1);
        assert_eq!(text(&record, "shape"), "world/config-v1");
        digests.push((expected.delta, text(&record, "digest")));
    }
    let digest = |name: &str| {
        digests
            .iter()
            .find(|(delta, _)| *delta == name)
            .map(|(_, found)| found.clone())
            .expect(name)
    };
    assert_eq!(digest("D1"), digest("D6"));
    assert_ne!(digest("D1"), digest("D2"));
    assert_ne!(digest("D2"), digest("D3"));
    assert_ne!(digest("D3"), digest("D4"));
    assert_ne!(digest("D4"), digest("D5"));
}

#[test]
fn a_bad_frozen_header_is_a_qualification_error() {
    let error = run("frozen-assay-v1\nD7\n", "").expect_err("bad header");
    assert!(
        error.contains("frozen header is not a declared variant"),
        "{error}"
    );
    let bare = run("frozen-assay-v1", "").expect_err("bare header");
    assert!(
        bare.contains("frozen header is not a declared variant"),
        "{bare}"
    );
}

fn owned(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}
