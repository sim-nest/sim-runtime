// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Binding and release-row facts for one installed extract.

use sim_kernel::{Datum, Symbol};

use super::installed_releases;
use super::package_line_digest;
use crate::command_steps::render;

fn row(name: &str, version: &str, recorded: &str, observed: &str) -> String {
    let datum = Datum::Node {
        tag: Symbol::qualified("world", "release-install-v1"),
        fields: vec![
            (Symbol::new("name"), Datum::String(name.to_owned())),
            (
                Symbol::new("observed-sha256"),
                Datum::String(observed.to_owned()),
            ),
            (
                Symbol::new("recorded-sha256"),
                Datum::String(recorded.to_owned()),
            ),
            (Symbol::new("version"), Datum::String(version.to_owned())),
        ],
    };
    render(&datum)
}

#[test]
fn a_package_line_or_one_row_supplies_nothing() {
    let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    assert_ne!(hash, package_line_digest());
    let one = row("sim-lib-world", "0.1.37", hash, hash);
    assert!(installed_releases(&one).is_empty());
    let line = package_line_digest();
    let copied = format!(
        "{}\n{}\n",
        row("sim-lib-world", "0.1.37", &line, &line),
        row("sim-lib-world", "0.1.37", &line, &line)
    );
    assert!(installed_releases(&copied).is_empty());
    let begin = "#(world/succession-v1 (begin \"package sim-lib-world 0.1.37 registry\") (origin \"registry\"))";
    assert!(installed_releases(begin).is_empty());
}

#[test]
fn a_mismatch_supplies_nothing() {
    let left = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let right = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let log = format!(
        "{}\n{}\n",
        row("sim-lib-world", "0.1.37", left, left),
        row("sim-lib-world", "0.1.37", right, right)
    );
    assert!(installed_releases(&log).is_empty());
    let split = format!(
        "{}\n{}\n",
        row("sim-lib-world", "0.1.37", left, right),
        row("sim-lib-world", "0.1.37", left, right)
    );
    assert!(installed_releases(&split).is_empty());
}

#[test]
fn the_sparse_cache_returns_the_selected_version() {
    let older = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let selected = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let dir = crate::converge::native_store::private_hold_dir();
    let path = dir.join("sim-lib-world");
    let mut bytes = b"\x03\x02\x00\x00\x00etag: \"unit\"\0".to_vec();
    for (version, cksum) in [("0.1.36", older), ("0.1.37", selected)] {
        bytes.extend(version.as_bytes());
        bytes.push(0);
        let json =
            format!("{{\"name\":\"sim-lib-world\",\"vers\":\"{version}\",\"cksum\":\"{cksum}\"}}");
        bytes.extend(json.as_bytes());
        bytes.push(0);
    }
    std::fs::write(&path, &bytes).unwrap();
    assert_eq!(
        crate::release::cksum_in_file(&path, "sim-lib-world", "0.1.37").as_deref(),
        Some(selected)
    );
    assert_eq!(
        crate::release::cksum_in_file(&path, "sim-lib-world", "0.1.36").as_deref(),
        Some(older)
    );
    let lines = format!(
        "{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.36\",\"cksum\":\"{older}\"}}\n{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.37\",\"cksum\":\"{selected}\"}}\n"
    );
    std::fs::write(&path, lines).unwrap();
    assert!(crate::release::cksum_in_file(&path, "sim-lib-world", "0.1.37").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

fn obligation(cksum: &str) -> crate::completion::ReleaseObligation {
    crate::completion::ReleaseObligation {
        name: "sim-lib-world".to_owned(),
        registry_published: false,
        source_release: cksum.to_owned(),
        version: "0.1.37".to_owned(),
        order: 0,
    }
}

fn nested_prefix() -> (std::path::PathBuf, std::path::PathBuf) {
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("prefix");
    std::fs::create_dir(&prefix).expect("prefix");
    (hold, prefix)
}

#[test]
fn a_planted_binding_does_not_publish_without_the_registry() {
    use std::os::unix::fs::PermissionsExt;
    let cksum = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let (hold, prefix) = nested_prefix();
    assert_eq!(
        super::plant_binding(&prefix, "sim lib", "0.1.37", cksum),
        Err("binding token")
    );
    super::plant_binding(&prefix, "sim-lib-world", "0.1.37", cksum).expect("plant");
    let mode = std::fs::symlink_metadata(prefix.join("registry-binding"))
        .expect("meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let planted = super::carry_binding(vec![obligation(cksum)], &prefix);
    assert!(!planted[0].registry_published);
    let gaps = crate::completion::release_claim_gaps(&planted);
    assert!(
        gaps.iter()
            .any(|gap| gap.claim == 21 && gap.reason == "unpublished-git-source:sim-lib-world")
    );
    let binding = super::retained_binding(&prefix);
    assert!(super::authenticates(
        &obligation(cksum),
        binding.as_ref(),
        Some(cksum)
    ));
    assert!(!super::authenticates(
        &obligation(cksum),
        binding.as_ref(),
        Some(other)
    ));
    assert!(!super::authenticates(
        &obligation(cksum),
        binding.as_ref(),
        None
    ));
    assert!(!super::authenticates(
        &obligation(other),
        binding.as_ref(),
        Some(cksum)
    ));
    assert_eq!(
        super::plant_binding(&prefix, "sim-lib-world", "0.1.37", other),
        Err("binding exists")
    );
    std::fs::remove_file(prefix.join("registry-binding")).expect("remove");
    super::plant_binding(&prefix, "sim-lib-world", "0.1.37", other).expect("other");
    let unpublished = super::carry_binding(vec![obligation(cksum)], &prefix);
    assert!(!unpublished[0].registry_published);
    let _ = std::fs::remove_dir_all(hold);
}

#[test]
#[ignore = "serial-observe"]
fn the_installer_retains_the_observed_checksum() {
    let local = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let (hold, prefix) = nested_prefix();
    assert_eq!(
        super::retain_registry_binding(&prefix, "sim lib", "0.1.37"),
        Err("binding token")
    );
    super::retain_registry_binding(&prefix, "sim-lib-world", "0.1.37").expect("retain");
    let binding = super::retained_binding(&prefix).expect("retained");
    assert_eq!(binding.name, "sim-lib-world");
    assert_eq!(binding.version, "0.1.37");
    assert_ne!(binding.cksum, local);
    assert_eq!(
        super::retain_registry_binding(&prefix, "sim-lib-world", "0.1.37"),
        Err("binding exists")
    );
    let published = super::carry_binding(vec![obligation(&binding.cksum)], &prefix);
    assert!(published[0].registry_published);
    let gaps = crate::completion::release_claim_gaps(&published);
    assert!(
        gaps.iter()
            .all(|gap| gap.reason != "unpublished-git-source:sim-lib-world")
    );
    let planted = super::carry_binding(vec![obligation(local)], &prefix);
    assert!(!planted[0].registry_published);
    let _ = std::fs::remove_dir_all(hold);
}

#[test]
fn two_bindings_or_a_symlink_stay_unpublished() {
    use std::os::unix::fs::symlink;
    let cksum = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let (hold, prefix) = nested_prefix();
    super::plant_binding(&prefix, "sim-lib-world", "0.1.37", cksum).expect("child");
    super::plant_binding(&hold, "sim-lib-world", "0.1.37", cksum).expect("parent");
    let doubled = super::carry_binding(vec![obligation(cksum)], &prefix);
    assert!(!doubled[0].registry_published);
    std::fs::remove_file(prefix.join("registry-binding")).expect("child binding");
    std::fs::remove_file(hold.join("registry-binding")).expect("parent binding");
    let real = hold.join("binding-body");
    std::fs::write(
        &real,
        format!("registry crates.io\nname sim-lib-world\nversion 0.1.37\ncksum {cksum}\n"),
    )
    .expect("body");
    symlink(&real, prefix.join("registry-binding")).expect("symlink");
    let linked = super::carry_binding(vec![obligation(cksum)], &prefix);
    assert!(!linked[0].registry_published);
    let _ = std::fs::remove_dir_all(hold);
}
