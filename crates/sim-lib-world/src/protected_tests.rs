// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use sim_kernel::Datum;

use crate::command::WorldCommandLib;
use crate::command::dispatch_argv;

use super::super::{SOURCE_CONCLUSION, SOURCE_FACT, SOURCE_KIND, WorldProduct};

fn run(input: &str, defect: &str) -> Result<Datum, String> {
    let lib = WorldCommandLib::new().map_err(|error| error.to_string())?;
    let mut argv = vec!["sim".to_owned(), "produce".to_owned(), input.to_owned()];
    if !defect.is_empty() {
        argv.push(defect.to_owned());
    }
    dispatch_argv(&lib, &argv)
}

fn tag(value: &Datum) -> String {
    let Datum::Node { tag, .. } = value else {
        panic!("production record is not a node");
    };
    tag.as_qualified_str()
}

fn field<'a>(value: &'a Datum, name: &str) -> &'a Datum {
    let Datum::Node { fields, .. } = value else {
        panic!("production record is not a node");
    };
    fields
        .iter()
        .find(|(key, _)| key.as_qualified_str() == name)
        .map(|(_, found)| found)
        .unwrap_or_else(|| panic!("missing {name}"))
}

fn text(value: &Datum, name: &str) -> String {
    match field(value, name) {
        Datum::String(text) => text.clone(),
        Datum::Nil => String::new(),
        other => panic!("{name} is {other:?}"),
    }
}

fn flag(value: &Datum, name: &str) -> bool {
    match field(value, name) {
        Datum::Bool(flag) => *flag,
        other => panic!("{name} is {other:?}"),
    }
}

fn number(value: &Datum, name: &str) -> u64 {
    let Datum::Number(number) = field(value, name) else {
        panic!("{name} is not a count");
    };
    number.canonical.parse().expect(name)
}

fn list(value: &Datum, name: &str) -> Vec<String> {
    let Datum::Vector(items) = field(value, name) else {
        panic!("{name} is not a vector");
    };
    items
        .iter()
        .map(|item| match item {
            Datum::String(text) => text.clone(),
            other => panic!("{name} item {other:?}"),
        })
        .collect()
}

#[test]
fn the_loaded_production_uses_the_projector_and_closes() {
    let input = "alpha-production";
    let record = run(input, "").expect("production");
    assert_eq!(tag(&record), "world/protected-production-v1");
    let product = WorldProduct::bundled().expect("product");
    let image = super::component_image(input).expect("image");
    let compared = super::project::project_installed(&product, &image).expect("installed");
    let bare = product
        .project(
            SOURCE_KIND,
            SOURCE_FACT,
            Datum::String(input.to_owned()),
            None,
        )
        .expect("bare");
    assert_eq!(text(&record, "digest"), hex(&compared.digest.bytes));
    assert_eq!(
        text(&record, "baseline-digest"),
        hex(&compared.baseline.bytes)
    );
    assert_eq!(text(&record, "witness"), text(&record, "digest"));
    assert_ne!(text(&record, "witness"), text(&record, "credential"));
    assert_ne!(text(&record, "digest"), hex(&bare.result.digest.0.bytes));
    assert_eq!(text(&record, "kind"), compared.kind);
    assert!(flag(&record, "changed"));
    assert_eq!(
        list(&record, "changed-facts")
            .into_iter()
            .collect::<BTreeSet<_>>(),
        compared.changed_facts.into_iter().collect::<BTreeSet<_>>()
    );
    assert!(list(&record, "conclusions").contains(&SOURCE_CONCLUSION.to_owned()));
    assert!(number(&record, "graph-facts") > 0);
    assert_eq!(number(&record, "effects"), 0);
    assert_eq!(text(&record, "closure"), "verified");
    assert_eq!(number(&record, "performer-calls"), 1);
    assert_eq!(text(&record, "purpose"), super::PRODUCT_PURPOSE);
    assert_ne!(text(&record, "issuer"), text(&record, "purpose-grant"));
    assert_eq!(text(&record, "shape"), "world/config-v1");
    assert_eq!(text(&record, "kind"), SOURCE_KIND);
    assert!(
        image
            .windows(input.len())
            .any(|window| window == input.as_bytes())
    );
    assert!(
        image
            .windows(PROVIDER_MARK.len())
            .any(|window| window == PROVIDER_MARK)
    );
    let artifact = super::identify(Datum::Bytes(image.clone())).expect("artifact");
    let qualified = super::issue::qualify(&image).expect("qualify");
    let credential = super::issue::installation_id(&qualified, 100, false).expect("installation");
    assert_eq!(text(&record, "artifact"), hex(&artifact.bytes));
    assert_eq!(text(&record, "issuer"), hex(&qualified.qualification.bytes));
    assert_eq!(text(&record, "credential"), hex(&credential.bytes));
    assert_ne!(text(&record, "credential"), text(&record, "artifact"));
    assert!(
        super::project::accepted_projection(
            &product,
            &Datum::String(text(&record, "digest")),
            &text(&record, "credential"),
        )
        .is_some()
    );
    assert!(
        super::project::accepted_projection(
            &product,
            &Datum::String(text(&record, "credential")),
            &text(&record, "credential"),
        )
        .is_none()
    );
    assert!(
        super::project::accepted_projection(
            &product,
            &Datum::String(text(&record, "artifact")),
            &text(&record, "credential"),
        )
        .is_none()
    );
    let source = include_str!("provider.rs");
    let source_id = super::identify(Datum::String(source.to_owned())).expect("source");
    assert_eq!(text(&record, "source"), hex(&source_id.bytes));
    let toolchain = include_str!("../../../rust-toolchain.toml");
    assert_eq!(
        text(&record, "toolchain"),
        hex(Sha256::digest(toolchain.as_bytes()).as_slice())
    );
    assert!(flag(&record, "projected"));
}

const PROVIDER_MARK: &[u8] = b"fn config(";

#[test]
fn an_unchanged_semantic_input_has_no_changed_facts() {
    let record = run(super::PREVIOUS_OBSERVATION, "").expect("unchanged");
    let product = WorldProduct::bundled().expect("product");
    let image = super::component_image(super::PREVIOUS_OBSERVATION).expect("image");
    let compared = super::project::project_installed(&product, &image).expect("installed");
    let bare = product
        .project(
            SOURCE_KIND,
            SOURCE_FACT,
            Datum::String(super::PREVIOUS_OBSERVATION.to_owned()),
            None,
        )
        .expect("bare");
    assert!(!flag(&record, "changed"));
    assert!(list(&record, "changed-facts").is_empty());
    assert_eq!(text(&record, "digest"), hex(&compared.digest.bytes));
    assert_eq!(text(&record, "digest"), text(&record, "baseline-digest"));
    assert_ne!(text(&record, "digest"), hex(&bare.result.digest.0.bytes));
    assert_eq!(text(&record, "closure"), "verified");
}

#[test]
fn a_substring_export_does_not_resolve() {
    let image = super::component_image("alpha-production").expect("image");
    let marker = b"project world/config-v1";
    let at = image
        .windows(marker.len())
        .position(|window| window == marker)
        .expect("export");
    let mut tampered = image.clone();
    tampered[at..at + b"inspect".len()].copy_from_slice(b"inspect");
    assert!(super::issue::qualify(&tampered).is_err());
    assert!(super::issue::qualify(&image).is_ok());
}

#[test]
fn a_second_production_does_not_perform_again() {
    let input = "replay-subject";
    let first = run(input, "").expect("first");
    let second = run(input, "").expect("second");
    assert_eq!(number(&first, "performer-calls"), 1);
    assert_eq!(number(&second, "performer-calls"), 1);
    assert_eq!(number(&second, "passes"), 2);
    assert_eq!(text(&first, "artifact"), text(&second, "artifact"));
}

#[test]
fn the_receiver_refuses_purpose_and_credential_defects() {
    let cases = [
        ("", "missing-input"),
        ("beta", "missing-purpose"),
        ("beta", "wrong-purpose"),
        ("beta", "diagnostic-canary"),
        ("beta", "diagnostic-domain"),
        ("beta", "revoked-purpose"),
        ("beta", "expired-purpose"),
        ("beta", "missing-credential"),
        ("beta", "wrong-credential"),
        ("beta", "revoked-credential"),
        ("beta", "expired-credential"),
        ("beta", "confined"),
        ("beta", "unknown-defect"),
    ];
    for (input, defect) in cases {
        let record = if defect == "missing-input" {
            run(input, "").expect("empty input")
        } else {
            run(input, defect).expect(defect)
        };
        assert_eq!(tag(&record), "world/protected-refusal-v1", "{defect}");
        let reason = if defect == "missing-input" {
            "missing-input"
        } else if defect == "diagnostic-canary" || defect == "diagnostic-domain" {
            "diagnostic-purpose"
        } else if defect == "confined" {
            "confinement-absent"
        } else {
            defect
        };
        assert_eq!(text(&record, "reason"), reason, "{defect}");
        assert!(!flag(&record, "projected"), "{defect}");
        assert_eq!(text(&record, "closure"), "refused", "{defect}");
        assert!(number(&record, "graph-facts") > 0, "{defect}");
        if matches!(
            defect,
            "missing-purpose"
                | "wrong-purpose"
                | "diagnostic-canary"
                | "diagnostic-domain"
                | "revoked-purpose"
                | "expired-purpose"
                | "unknown-defect"
                | "missing-input"
        ) {
            assert!(matches!(field(&record, "artifact"), Datum::Nil), "{defect}");
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    super::hex(bytes)
}
