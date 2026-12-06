// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use sim_kernel::{Datum, Symbol};

fn rows<'a>(record: &'a Datum, tag: &str) -> &'a [(Symbol, Datum)] {
    match record {
        Datum::Node {
            tag: found, fields, ..
        } if found.as_qualified_str() == tag => fields,
        other => panic!("expected {tag}, got {other:?}"),
    }
}

fn text(fields: &[(Symbol, Datum)], name: &str) -> String {
    match fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
    {
        Some(Datum::String(value)) => value.clone(),
        other => panic!("missing {name}: {other:?}"),
    }
}

fn number(fields: &[(Symbol, Datum)], name: &str) -> u64 {
    match fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
    {
        Some(Datum::Number(value)) => value.canonical.parse().expect("count"),
        other => panic!("missing {name}: {other:?}"),
    }
}

fn flag(fields: &[(Symbol, Datum)], name: &str) -> bool {
    match fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
    {
        Some(Datum::Bool(value)) => *value,
        other => panic!("missing {name}: {other:?}"),
    }
}

#[test]
fn native_fixed_before_a_catalog_is_a_gap() {
    let _reset = CatalogReset;
    super::native_pass::force_catalog_unseen(true);
    let record = super::catalog("native-fixed").expect("early fixed");
    let fields = rows(&record, "world/deliver-gap-v1");
    assert_eq!(text(fields, "reason"), "native-uncommitted");
    assert_eq!(text(fields, "realization"), "native");
    assert_eq!(number(fields, "effects"), 0);
    let again = super::catalog("native-fixed").expect("early fixed stays uncached");
    assert_eq!(
        text(rows(&again, "world/deliver-gap-v1"), "reason"),
        "native-uncommitted"
    );
    super::native_pass::force_catalog_unseen(false);
    let first = super::catalog("native").expect("native catalog");
    assert!(!flag(rows(&first, "world/deliver-v1"), "noop"));
    let second = super::catalog("native-fixed").expect("fixed");
    let fixed = rows(&second, "world/deliver-v1");
    assert!(flag(fixed, "noop"));
    assert_eq!(number(fixed, "effects"), 0);
    assert_eq!(number(fixed, "subprocesses"), 0);
}

struct CatalogReset;

impl Drop for CatalogReset {
    fn drop(&mut self) {
        super::native_pass::force_catalog_unseen(false);
    }
}

#[test]
fn native_fixed_after_the_catalog_does_no_work() {
    let first = super::catalog("native").expect("native catalog");
    let qualified = rows(&first, "world/deliver-v1");
    assert_eq!(text(qualified, "realization"), "native");
    assert!(!flag(qualified, "noop"));
    assert_eq!(number(qualified, "effects"), 0);
    assert_eq!(text(qualified, "disclosure"), "policy/no-v3-disclosure");
    assert!(!qualified.iter().any(|(_, value)| match value {
        Datum::Vector(rows) => rows.iter().any(|row| format!("{row:?}").contains("model/")),
        _ => format!("{value:?}").contains("model/"),
    }));
    let second = super::catalog("native-fixed").expect("fixed");
    let fixed = rows(&second, "world/deliver-v1");
    assert_eq!(text(fixed, "realization"), "native");
    assert!(flag(fixed, "noop"));
    assert_eq!(number(fixed, "effects"), 0);
    assert_eq!(number(fixed, "subprocesses"), 0);
    assert!(flag(fixed, "resident"));
    assert_eq!(text(fixed, "disclosure"), "policy/no-v3-disclosure");
    let repeated = super::catalog("native").expect("catalog stays qualified");
    assert!(!flag(rows(&repeated, "world/deliver-v1"), "noop"));
}
