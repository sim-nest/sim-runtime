// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Selects one sealed conclusion from the commissioned assay.
//!
//! The selector reads that obligation, takes the sealed program for its
//! facts, and builds the source-deck leaf. When the worker marker is mounted,
//! this process evaluates the supplied program and exits with the comparison.

use std::io::Write;
use std::path::Path;
use std::process::exit;

use sim_lib_roadmap_runner::{ProofCatalog, ProofLeaf};

const MARKER: &str = "/input/lc06-run-proof";

#[test]
fn catalog_selects_conclusion_23() {
    if Path::new(MARKER).is_file() {
        evaluate_mounted_proof();
    }
    let row = crate::assay_oracle::oracle_rows()
        .iter()
        .find(|row| row.leaf == "conclusion/23")
        .expect("conclusion/23");
    assert_eq!(row.requirement, "assay/conclusion/23");
    assert_eq!(
        row.facts,
        ["stable/23", "change/proof-code-alpha"].as_slice()
    );
    let selected = super::code_for(row.facts.iter().copied());
    assert_eq!(selected, super::eval::PROOF_ALPHA);
    let facts = row
        .facts
        .iter()
        .map(|fact| (*fact).to_owned())
        .collect::<Vec<_>>();
    let leaf = super::predicate_from("conclusion/23", selected, &facts, &facts, &facts)
        .expect("sealed leaf");
    let ProofLeaf::SourceDeckPredicate {
        name,
        actual_deck,
        expected_deck,
        ..
    } = &leaf
    else {
        panic!("source deck");
    };
    assert_eq!(name, "conclusion/23");
    assert_eq!(actual_deck, expected_deck);
    let sealed_deck = super::evaluate(selected, &facts);
    assert_eq!(actual_deck, &sealed_deck);
    let deck_line = sealed_deck.lines().next().expect("deck line").to_owned();
    assert!(!deck_line.is_empty());
    let catalog = ProofCatalog::new([leaf]).expect("catalog");
    assert_eq!(
        catalog.leaf("conclusion/23").expect("stored leaf").name(),
        "conclusion/23"
    );
    let changed = format!("{selected}\nchanged");
    let changed_leaf = super::predicate_from("conclusion/23", &changed, &facts, &facts, &facts)
        .expect("changed leaf");
    let ProofLeaf::SourceDeckPredicate {
        actual_deck: changed_deck,
        expected_deck: changed_expected,
        ..
    } = &changed_leaf
    else {
        panic!("source deck");
    };
    assert_ne!(changed_deck, changed_expected);
    let changed_line = super::evaluate(&changed, &facts)
        .lines()
        .next()
        .expect("changed line")
        .to_owned();
    assert_ne!(changed_line, deck_line);
    if let Ok(path) = std::env::var("LC06_SELECTED_PROOF") {
        let exe = std::env::current_exe().expect("test executable");
        std::fs::write(
            path,
            format!(
                "SELECTED {selected}\nDECK {deck_line}\nCHANGED {changed_line}\nFILTER catalog_selects_conclusion_23\nEXE {}\n",
                exe.display()
            ),
        )
        .expect("selection record");
    }
}

fn evaluate_mounted_proof() -> ! {
    let program = std::fs::read_to_string("/input/check").unwrap_or_else(|error| {
        fail_child(&format!("check: {error}"));
    });
    let body = std::fs::read_to_string("/input/body").unwrap_or_else(|error| {
        fail_child(&format!("body: {error}"));
    });
    let texts = vec![body];
    let actual = super::evaluate(&program, &texts);
    let sealed = super::code_for(["stable/23", "change/proof-code-alpha"]);
    let expected = super::evaluate(sealed, &texts);
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(actual.as_bytes());
    let _ = stdout.write_all(b"\n");
    let _ = stdout.flush();
    exit(if actual == expected { 0 } else { 9 });
}

fn fail_child(detail: &str) -> ! {
    let mut stderr = std::io::stderr();
    let _ = stderr.write_all(detail.as_bytes());
    let _ = stderr.write_all(b"\n");
    let _ = stderr.flush();
    exit(9);
}
