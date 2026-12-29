// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use sha2::{Digest, Sha256};
use sim_kernel::Datum;

use super::super::native_bundle_from_log;

// The one captured byte set World and the SDK
// release foreign pack both read: a
// `#(world/succession-v1 ...)` producer record.
// Both tests pin this exact string by SHA-256.
const SHARED_RECORD: &str = r#"#(world/succession-v1 (change "shade-1") (change-id "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc") (closed "portable") (converge-first 1) (converge-second 0) (deliver-first 1) (deliver-second 0) (effects 0) (holds 0) (input-ids ["cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc" "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"]) (land 1) (linux "absent") (observed 3) (origin "registry") (postimage "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb") (preimage "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa") (project "lantern") (proved 3) (record "change shade-1; project lantern; origin registry; closed portable") (recovery "match") (recovery-reads 2) (resident true) (seal 2) (subprocesses 0))"#;
const SHARED_RECORD_SHA256: &str =
    "af47771870f16ce4404697a549704c3a79abcfdb2bd1123b83a9c7d86de9556f";

fn bucket<'a>(bundle: &'a Datum, name: &str) -> Vec<&'a Datum> {
    let Datum::Node { fields, .. } = bundle else {
        return Vec::new();
    };
    fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .and_then(|(_, value)| match value {
            Datum::Vector(rows) => Some(rows.iter().collect()),
            _ => None,
        })
        .unwrap_or_default()
}

fn field<'a>(record: &'a Datum, name: &str) -> Option<&'a Datum> {
    let Datum::Node { fields, .. } = record else {
        return None;
    };
    fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
}

fn as_string(value: &Datum) -> Option<&str> {
    match value {
        Datum::String(value) => Some(value.as_str()),
        _ => None,
    }
}

fn as_int(value: &Datum) -> Option<u64> {
    match value {
        Datum::Number(value) => value.canonical.parse().ok(),
        _ => None,
    }
}

#[test]
fn world_reads_the_shared_captured_record() {
    assert_eq!(
        hex(&Sha256::digest(SHARED_RECORD.as_bytes())),
        SHARED_RECORD_SHA256,
        "the shared byte set changed"
    );
    let log = format!("WORLD_VERSION 0.1.32\n{SHARED_RECORD}\n");
    let bundle = native_bundle_from_log(&log).expect("bundle projection");
    let succession = bucket(&bundle, "succession");
    assert_eq!(succession.len(), 1, "producer roles not preserved");
    let record = succession[0];
    assert_eq!(
        as_int(field(record, "converge-first").expect("converge-first")),
        Some(1)
    );
    assert_eq!(
        as_int(field(record, "converge-second").expect("converge-second")),
        Some(0)
    );
    assert_eq!(
        as_int(field(record, "deliver-first").expect("deliver-first")),
        Some(1)
    );
    assert_eq!(
        as_int(field(record, "deliver-second").expect("deliver-second")),
        Some(0)
    );
    assert_eq!(as_int(field(record, "holds").expect("holds")), Some(0));
    assert_eq!(as_int(field(record, "land").expect("land")), Some(1));
    assert_eq!(
        as_string(field(record, "recovery").expect("recovery")),
        Some("match")
    );
    assert_eq!(
        as_string(field(record, "closed").expect("closed")),
        Some("portable")
    );
    assert_eq!(
        as_string(field(record, "linux").expect("linux")),
        Some("absent")
    );
    assert_eq!(
        as_string(field(record, "project").expect("project")),
        Some("lantern")
    );
    // One producer exit changed: the bundle still
    // parses, and the record actually carries it.
    let changed = SHARED_RECORD.replacen("(converge-second 0)", "(converge-second 1)", 1);
    let log = format!("WORLD_VERSION 0.1.32\n{changed}\n");
    let bundle = native_bundle_from_log(&log).expect("bundle still parses");
    let succession = bucket(&bundle, "succession");
    assert_eq!(succession.len(), 1);
    assert_eq!(
        as_int(field(succession[0], "converge-second").expect("converge-second")),
        Some(1),
        "the bundle projection lost the changed producer exit"
    );
    // A synthetic fixture described as a retained
    // capture: without the world version header the
    // bundle projection refuses it.
    let gaps = native_bundle_from_log(SHARED_RECORD)
        .expect_err("synthetic fixture is not a retained capture");
    assert!(gaps.iter().any(|gap| gap.reason == "support-2"), "{gaps:?}");
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
