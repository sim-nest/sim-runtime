// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use sim_kernel::Datum;

use super::super::{SealDomain, derive_completion, native_bundle_from_log};
use super::linux_native_tests::succession_log;
use super::linux_stage_lines::inputs_for;

fn land_count(bundle: &Datum) -> usize {
    let Datum::Node { fields, .. } = bundle else {
        return 0;
    };
    fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == "land")
        .and_then(|(_, value)| match value {
            Datum::Vector(rows) => Some(rows.len()),
            _ => None,
        })
        .unwrap_or(0)
}

#[test]
fn guest_records_are_bound_to_their_issued_commands() {
    // Healthy control: the retained sequence carries
    // a provision, then land1 and land2, all exit
    // zero. Only the two land attempts count.
    let log = succession_log(true);
    let bundle = native_bundle_from_log(&log).expect("bundle");
    assert_eq!(land_count(&bundle), 2, "provision counted as a land");
    let inputs = inputs_for(&log);
    let seal = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect("full sequence retained");
    assert_eq!(seal.domain, SealDomain::LinuxNative);
    // One required exit changed: the provision record
    // no longer says provisioned, so it joins the
    // land records. The stdout shape is preserved,
    // but both land projections see failure.
    let changed = log.replacen("(reason \"provisioned\")", "(reason \"refused\")", 1);
    let bundle = native_bundle_from_log(&changed).expect("bundle after reason change");
    assert_eq!(land_count(&bundle), 3);
    let inputs = inputs_for(&changed);
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("counted provision breaks both land projections");
    let reasons: Vec<_> = gaps.iter().map(|gap| gap.reason.as_str()).collect();
    assert!(reasons.contains(&"support-3"), "{reasons:?}");
    assert!(reasons.contains(&"support-4"), "{reasons:?}");
    // The first land attempt's required write count
    // changed: the stdout shape is preserved, and
    // the land pair projection sees failure while
    // the journal projection still binds.
    let changed = log.replacen("(writes 1)", "(writes 0)", 1);
    let inputs = inputs_for(&changed);
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("first land write count changed");
    let reasons: Vec<_> = gaps.iter().map(|gap| gap.reason.as_str()).collect();
    assert!(reasons.contains(&"support-3"), "{reasons:?}");
    assert!(!reasons.contains(&"support-4"), "{reasons:?}");
}
