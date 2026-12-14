// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout facts for the installer extract and the binding read.

use std::fs;
use std::os::unix::fs::symlink;

use crate::completion::ReleaseObligation;
use crate::completion::observe_registry;

fn obligation(cksum: &str) -> ReleaseObligation {
    ReleaseObligation {
        name: env!("CARGO_PKG_NAME").to_owned(),
        registry_published: false,
        source_release: cksum.to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        order: 0,
    }
}

#[test]
fn one_extract_under_a_cargo_home_prefix_is_one_root() {
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("cargo-home");
    let wanted = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let extract = prefix
        .join("registry/src/index.crates.io-test")
        .join(&wanted);
    fs::create_dir_all(&extract).expect("extract");
    let found = super::installer_extract(&prefix).expect("one extract");
    assert_eq!(found, extract);
    let other = prefix.join("registry/src/other-index").join(&wanted);
    fs::create_dir_all(&other).expect("other");
    assert!(super::installer_extract(&prefix).is_none());
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_symlink_binding_is_not_the_observed_checksum() {
    let observed =
        observe_registry(env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")).expect("observe");
    let (hold, prefix) = {
        let hold = crate::converge::native_store::private_hold_dir();
        let prefix = hold.join("prefix");
        fs::create_dir(&prefix).expect("prefix");
        (hold, prefix)
    };
    let body = format!(
        "registry crates.io\nname {}\nversion {}\ncksum {observed}\n",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    );
    let real = hold.join("binding-body");
    fs::write(&real, body).expect("body");
    symlink(&real, prefix.join("registry-binding")).expect("symlink");
    assert!(super::retained_binding(&prefix).is_none());
    let linked = super::carry_binding(vec![obligation(&observed)], &prefix);
    assert!(!linked[0].registry_published);
    let gaps = crate::completion::release_claim_gaps(&linked);
    assert!(gaps.iter().any(|gap| {
        gap.claim == 21
            && gap.reason == format!("unpublished-git-source:{}", env!("CARGO_PKG_NAME"))
    }));
    let _ = fs::remove_dir_all(hold);
}
