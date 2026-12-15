// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};
use sim_incremental_core::projection::FactId;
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
fn installed_production_retains_only_the_selected_input_once() {
    struct Fixture(std::path::PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            crate::stage_one::set_stage_observation_root(None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let fixture = Fixture(crate::converge::native_store::private_hold_dir());
    crate::stage_one::set_stage_observation_root(Some(fixture.0.clone()));
    assert!(crate::stage_one::begin_succession());
    let input = "protect-change bramble provider/marker observed marker-next";
    let export = format!(
        "export world/succession-export-v1\npackage sim-lib-world {} registry\nlinux native\nproject bramble\ninput provider/widget observed widget-body\n",
        env!("CARGO_PKG_VERSION")
    );
    let record = crate::succeed::run(&export, input).expect("selected");
    let before = crate::stage_one::publish_succession(&record).expect("succession");
    assert_eq!(
        tag(&run(input, "revoked-purpose").expect("refusal")),
        "world/protected-refusal-v1"
    );
    assert_eq!(
        tag(&run(
            "protect-change other provider/marker observed marker-next",
            ""
        )
        .expect("other input")),
        "world/protected-production-v1"
    );
    assert_eq!(crate::stage_one::read_succession().as_ref(), Some(&before));
    let produced = run(input, "").expect("installed production");
    let retained = crate::stage_one::read_succession().expect("protected use");
    assert_eq!(retained.lines().count(), before.lines().count() + 1);
    let row = retained.lines().last().unwrap();
    for (key, source) in [
        ("credential", "credential"),
        ("qualification", "issuer"),
        ("artifact", "artifact"),
        ("grant-id", "purpose-grant"),
    ] {
        assert!(
            row.contains(&format!("({key} \"{}\")", text(&produced, source))),
            "{row}"
        );
    }
    let bundle = crate::completion::native_bundle_from_log(&retained).expect("bundle");
    crate::evidence::release_claim::protected_claim::admit(
        &crate::succeed::occurrence_of(&retained),
        &bundle,
    )
    .expect("protected checker");
    run(input, "").expect("retry");
    assert_eq!(
        crate::stage_one::read_succession().as_ref(),
        Some(&retained)
    );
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
    let changed_facts = list(&record, "changed-facts");
    assert_eq!(
        changed_facts.iter().cloned().collect::<BTreeSet<_>>(),
        compared
            .changed_facts
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
    );
    let changed_ids = changed_facts
        .iter()
        .map(|fact| FactId::new(fact.clone()).expect("fact"))
        .collect::<Vec<_>>();
    let affected = product
        .state
        .closure
        .affected(changed_ids.iter().cloned())
        .into_iter()
        .map(|conclusion| conclusion.as_str().to_owned())
        .collect::<BTreeSet<_>>();
    assert_eq!(
        list(&record, "affected")
            .into_iter()
            .collect::<BTreeSet<_>>(),
        affected
    );
    assert!(!affected.is_empty());
    assert!(affected.len() < number(&record, "graph-conclusions") as usize);
    let mut expected_explanations = BTreeSet::new();
    for conclusion in product.state.closure.affected(changed_ids.iter().cloned()) {
        for fact in &changed_ids {
            if let Ok(explanation) = product.state.closure.explain(&conclusion, fact) {
                expected_explanations.insert(format!(
                    "{} {}",
                    explanation.conclusion.as_str(),
                    explanation.fact.as_str()
                ));
            }
        }
    }
    let explanations = list(&record, "explanations");
    assert_eq!(
        explanations.iter().cloned().collect::<BTreeSet<_>>(),
        expected_explanations
    );
    for explanation in &explanations {
        let fact = explanation
            .rsplit_once(' ')
            .map(|(_, fact)| fact)
            .expect("explanation");
        assert!(changed_facts.iter().any(|changed| changed == fact));
    }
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
            .windows(GENERATED_MARK.len())
            .any(|window| window == GENERATED_MARK)
    );
    assert!(
        !image
            .windows(SOURCE_MARK.len())
            .any(|window| window == SOURCE_MARK)
    );
    let (executed_shape, executed_input) =
        super::codegen::execute(&qualified_generated(&image)).expect("execute");
    assert_eq!(executed_shape, "world/config-v1");
    assert_eq!(executed_input, input);
    let component = super::identify(Datum::Bytes(image.clone())).expect("component");
    let qualified = super::issue::qualify(&image).expect("qualify");
    let credential = super::issue::installation_id(&qualified, 100, false).expect("installation");
    let m5 = super::project::m5_artifact(&component, &compared.digest).expect("m5");
    assert_eq!(text(&record, "component"), hex(&component.bytes));
    assert_eq!(text(&record, "artifact"), hex(&m5.bytes));
    assert_ne!(text(&record, "artifact"), text(&record, "component"));
    assert_eq!(text(&record, "issuer"), hex(&qualified.qualification.bytes));
    assert_eq!(text(&record, "credential"), hex(&credential.bytes));
    assert_ne!(text(&record, "credential"), text(&record, "artifact"));
    assert_ne!(text(&record, "artifact"), text(&record, "digest"));
    let purpose_only = super::identify(super::node(
        "product-purpose-v1",
        vec![("purpose", Datum::String(super::PRODUCT_PURPOSE.to_owned()))],
    ))
    .expect("purpose-only");
    let bound = super::identify(super::node(
        "product-purpose-v1",
        vec![
            (
                "authority",
                Datum::String(super::PURPOSE_AUTHORITY.to_owned()),
            ),
            ("expires", Datum::String("100".to_owned())),
            ("now", Datum::String("1".to_owned())),
            ("purpose", Datum::String(super::PRODUCT_PURPOSE.to_owned())),
            ("revoked", Datum::Bool(false)),
        ],
    ))
    .expect("bound");
    assert_eq!(text(&record, "purpose-grant"), hex(&bound.bytes));
    assert_ne!(text(&record, "purpose-grant"), hex(&purpose_only.bytes));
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
    assert!(
        super::project::accepted_projection(
            &product,
            &Datum::String(text(&record, "component")),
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

const GENERATED_MARK: &[u8] = b"sim-generated-dispatch-v1";
const SOURCE_MARK: &[u8] = b"include_str!(\"provider.rs\")";

fn qualified_generated(image: &[u8]) -> Vec<u8> {
    super::issue::qualify(image).expect("qualify").generated
}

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
    assert!(list(&record, "affected").is_empty());
    assert!(list(&record, "explanations").is_empty());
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
    let source = include_str!("provider.rs").as_bytes();
    let mut pasted = Vec::new();
    pasted.extend_from_slice(b"sim-protected-component-v1\n");
    write_section(&mut pasted, "generated", source);
    write_section(&mut pasted, "input", b"alpha-production");
    write_section(&mut pasted, "export", b"project world/config-v1\n");
    assert!(super::issue::qualify(&pasted).is_err());
}

fn write_section(image: &mut Vec<u8>, name: &str, body: &[u8]) {
    image.extend_from_slice(name.as_bytes());
    image.push(b'\n');
    image.extend_from_slice(body.len().to_string().as_bytes());
    image.push(b'\n');
    image.extend_from_slice(body);
    image.push(b'\n');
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
        ("beta", "wrong-authority"),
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
                | "wrong-authority"
                | "diagnostic-canary"
                | "diagnostic-domain"
                | "revoked-purpose"
                | "expired-purpose"
                | "unknown-defect"
                | "missing-input"
        ) {
            assert!(matches!(field(&record, "artifact"), Datum::Nil), "{defect}");
        }
        if defect == "missing-purpose" || defect == "unknown-defect" {
            assert!(
                matches!(field(&record, "purpose-grant"), Datum::Nil),
                "{defect}"
            );
        } else {
            let grant = text(&record, "purpose-grant");
            assert!(!grant.is_empty(), "{defect}");
            let purpose_only = super::identify(super::node(
                "product-purpose-v1",
                vec![("purpose", Datum::String(super::PRODUCT_PURPOSE.to_owned()))],
            ))
            .expect("purpose-only");
            assert_ne!(grant, hex(&purpose_only.bytes), "{defect}");
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    super::hex(bytes)
}

#[path = "protected_frozen_tests.rs"]
mod frozen_production;
