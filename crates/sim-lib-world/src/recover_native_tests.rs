// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use sim_kernel::{Datum, Symbol};

use super::native_record;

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

#[test]
fn native_before_a_recovery_is_a_gap() {
    let record = native_record(false);
    let fields = rows(&record, "world/recover-gap-v1");
    assert_eq!(text(fields, "reason"), "native-uncommitted");
    assert_eq!(number(fields, "effects"), 0);
}

#[test]
fn native_after_stop_records_zero_work() {
    let first = super::run("stop").expect("stop");
    let stopped = rows(&first, "world/recover-v1");
    assert_eq!(text(stopped, "case"), "stop");
    assert_ne!(number(stopped, "invokes"), 0);
    assert_eq!(number(stopped, "effects"), 0);
    let second = super::run("native").expect("native");
    let fixed = rows(&second, "world/recover-v1");
    assert_eq!(text(fixed, "case"), "native");
    assert_eq!(number(fixed, "invokes"), 0);
    assert_eq!(number(fixed, "effects"), 0);
    assert_eq!(number(fixed, "subprocesses"), 0);
    let again = super::run("native").expect("cached native");
    assert_eq!(again, second);
}
