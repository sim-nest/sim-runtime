// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[test]
fn an_unrelated_change_does_not_land() {
    let postimage =
        super::super::drive::foreign_postimage().unwrap_or_else(|_| panic!("postimage"));
    let bound = super::super::bound_change(&postimage);
    let unrelated = if bound.starts_with('0') {
        "f".repeat(64)
    } else {
        "0".repeat(64)
    };
    assert_ne!(unrelated, bound);
    assert_eq!(unrelated.len(), 64);

    let healthy = super::repo("bound-change");
    super::write(&healthy, "src/a.txt", b"A\nb\nc\n");
    let landed = super::dispatch(&[
        "sim",
        "land",
        "checkout",
        &healthy.display().to_string(),
        &bound,
    ]);
    assert_eq!(super::tag(&landed), "world/land-checkout-v1");
    assert_eq!(super::text(&landed, "reason"), "landed");
    assert_eq!(super::text(&landed, "change"), bound);
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(fs::read(healthy.join("src/a.txt")).unwrap(), postimage);
    super::retire(&healthy);

    let adverse = super::repo("unrelated-change");
    super::write(&adverse, "src/a.txt", b"A\nb\nc\n");
    let refused = super::dispatch(&[
        "sim",
        "land",
        "checkout",
        &adverse.display().to_string(),
        &unrelated,
    ]);
    assert_eq!(super::tag(&refused), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&refused, "reason"), "unrelated-change");
    assert_eq!(super::number(&refused, "writes"), 0);
    assert_eq!(fs::read(adverse.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    super::retire(&adverse);
}
