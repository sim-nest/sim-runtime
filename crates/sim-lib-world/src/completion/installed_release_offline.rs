// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fixed local plants for one binding directory.
//!
//! Each case calls the store with a checksum the test supplies. The
//! retained file is read back on its own, and authentication is a
//! separate comparison of that retained checksum.

use std::fs;

use crate::completion::ReleaseObligation;

const GOOD: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const OTHER: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

fn row(cksum: &str) -> ReleaseObligation {
    ReleaseObligation {
        name: env!("CARGO_PKG_NAME").to_owned(),
        registry_published: false,
        source_release: cksum.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        order: 0,
    }
}

fn prefix() -> (std::path::PathBuf, std::path::PathBuf) {
    let hold = crate::converge::native_store::private_hold_dir();
    let dir = hold.join("prefix");
    fs::create_dir(&dir).expect("prefix");
    (hold, dir)
}

#[test]
fn an_older_plant_gives_way_to_the_fixed_checksum() {
    let (hold, dir) = prefix();
    super::plant_binding(&dir, env!("CARGO_PKG_NAME"), "0.0.1", OTHER).expect("old");
    super::plant_binding(
        &dir,
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        GOOD,
    )
    .expect("replace");
    let retained = super::retained_binding(&dir).expect("retained");
    assert_eq!(retained.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(retained.cksum, GOOD);
    assert!(super::authenticates(
        &row(GOOD),
        Some(&retained),
        Some(GOOD)
    ));
    assert!(!super::authenticates(
        &row(GOOD),
        Some(&retained),
        Some(OTHER)
    ));
    assert!(!super::authenticates(
        &row(OTHER),
        Some(&retained),
        Some(OTHER)
    ));
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_conflicting_plant_of_the_same_version_stays() {
    let (hold, dir) = prefix();
    super::plant_binding(
        &dir,
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        GOOD,
    )
    .expect("first");
    let err = super::plant_binding(
        &dir,
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        OTHER,
    )
    .expect_err("kept");
    assert_eq!(err, "binding exists");
    let retained = super::retained_binding(&dir).expect("retained");
    assert_eq!(retained.version, env!("CARGO_PKG_VERSION"));
    assert_eq!(retained.cksum, GOOD);
    assert!(super::authenticates(
        &row(GOOD),
        Some(&retained),
        Some(GOOD)
    ));
    assert!(!super::authenticates(
        &row(OTHER),
        Some(&retained),
        Some(OTHER)
    ));
    let _ = fs::remove_dir_all(hold);
}
