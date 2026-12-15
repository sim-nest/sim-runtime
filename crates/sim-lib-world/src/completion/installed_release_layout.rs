// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout facts for the installer extract and the binding read.

use std::fs;
use std::os::unix::fs::symlink;
use std::process::Command;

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

#[test]
fn a_previous_version_binding_is_replaced() {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let observed = observe_registry(name, version).expect("observe");
    let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("prefix");
    fs::create_dir(&prefix).expect("prefix");
    super::plant_binding(&prefix, name, "0.0.1", other).expect("old");
    super::retain_registry_binding(&prefix, name, version).expect("replace");
    let rows = super::carry_binding(vec![obligation(&observed)], &prefix);
    assert!(rows[0].registry_published, "the previous version stayed");
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_current_version_plant_is_not_replaced() {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let observed = observe_registry(name, version).expect("observe");
    let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("prefix");
    fs::create_dir(&prefix).expect("prefix");
    super::plant_binding(&prefix, name, version, other).expect("plant");
    let err = super::retain_registry_binding(&prefix, name, version).expect_err("kept");
    assert_eq!(err, "binding exists");
    let rows = super::carry_binding(vec![obligation(&observed)], &prefix);
    assert!(!rows[0].registry_published, "a planted digest was replaced");
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_fifo_or_long_binding_is_not_a_checksum() {
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("prefix");
    fs::create_dir(&prefix).expect("prefix");
    let parent = fs::File::open(&hold).expect("hold");
    rustix::fs::mkfifoat(
        &parent,
        "registry-binding",
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .expect("parent fifo");
    assert!(super::retained_binding(&prefix).is_none());
    let dir = fs::File::open(&prefix).expect("prefix fd");
    rustix::fs::mkfifoat(
        &dir,
        "registry-binding",
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .expect("prefix fifo");
    assert!(super::retained_binding(&prefix).is_none());
    let _ = fs::remove_file(prefix.join("registry-binding"));
    fs::write(prefix.join("registry-binding"), vec![b'a'; 513]).expect("long");
    assert!(super::retained_binding(&prefix).is_none());
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn an_older_version_does_not_replace_a_newer_binding() {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let observed = observe_registry(name, version).expect("observe");
    let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("prefix");
    fs::create_dir(&prefix).expect("prefix");
    super::retain_registry_binding(&prefix, name, version).expect("current");
    let err = super::plant_binding(&prefix, name, "0.0.1", other).expect_err("older");
    assert_eq!(err, "binding exists");
    let rows = super::carry_binding(vec![obligation(&observed)], &prefix);
    assert!(
        rows[0].registry_published,
        "the older writer unpublished the upgrade"
    );
    let body = fs::read_to_string(prefix.join("registry-binding")).expect("binding");
    assert!(body.contains(&format!("version {version}")));
    assert!(body.contains(&format!("cksum {observed}")));
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn an_active_prefix_binding_hides_a_parent_binding() {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let observed = observe_registry(name, version).expect("observe");
    let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("root");
    fs::create_dir(&prefix).expect("prefix");
    super::plant_binding(&hold, name, "0.0.1", other).expect("parent");
    super::retain_registry_binding(&prefix, name, version).expect("active");
    let rows = super::carry_binding(vec![obligation(&observed)], &prefix);
    assert!(
        rows[0].registry_published,
        "the parent binding hid the active file"
    );
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn one_directory_reached_by_two_paths_is_one_extract() {
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("root");
    let wanted = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let extract = prefix
        .join("registry/src/index.crates.io-test")
        .join(&wanted);
    fs::create_dir_all(&extract).expect("extract");
    let split = hold.join("cargo-home/registry");
    fs::create_dir_all(&split).expect("split");
    symlink(prefix.join("registry/src"), split.join("src")).expect("same directory");
    let found = super::installer_extract(&prefix).expect("one extract");
    assert_eq!(found, extract);
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn an_overlapping_older_writer_cannot_cover_a_newer_binding() {
    if let Ok(root) = std::env::var("LC11_BIND_RACE_ROOT") {
        let version = std::env::var("LC11_BIND_RACE_VERSION").expect("version");
        let cksum = std::env::var("LC11_BIND_RACE_CKSUM").expect("cksum");
        match super::plant_binding(
            std::path::Path::new(&root),
            env!("CARGO_PKG_NAME"),
            &version,
            &cksum,
        ) {
            Ok(()) | Err("binding exists") => std::process::exit(0),
            Err(reason) => {
                eprintln!("{reason}");
                std::process::exit(1);
            }
        }
    }
    let name = "completion::installed_release::installed_release_layout::an_overlapping_older_writer_cannot_cover_a_newer_binding";
    let base = "1111111111111111111111111111111111111111111111111111111111111111";
    let older = "2222222222222222222222222222222222222222222222222222222222222222";
    let newer = "3333333333333333333333333333333333333333333333333333333333333333";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("prefix");
    fs::create_dir(&prefix).expect("prefix");
    let exe = std::env::current_exe().expect("exe");
    for _ in 0..16 {
        let _ = fs::remove_file(prefix.join("registry-binding"));
        super::plant_binding(&prefix, env!("CARGO_PKG_NAME"), "0.0.1", base).expect("base");
        let mut children = Vec::new();
        for (version, cksum) in [("1.0.0", older), ("9.0.0", newer)] {
            children.push(
                Command::new(&exe)
                    .env("LC11_BIND_RACE_ROOT", &prefix)
                    .env("LC11_BIND_RACE_VERSION", version)
                    .env("LC11_BIND_RACE_CKSUM", cksum)
                    .arg("--exact")
                    .arg(name)
                    .arg("--nocapture")
                    .spawn()
                    .expect("writer"),
            );
        }
        for mut child in children {
            let status = child.wait().expect("wait");
            assert!(status.success(), "{status}");
        }
        let body = fs::read_to_string(prefix.join("registry-binding")).expect("binding");
        assert!(body.contains("version 9.0.0"), "{body}");
        assert!(body.contains(&format!("cksum {newer}")), "{body}");
        assert!(!body.contains("version 1.0.0"), "{body}");
        assert!(!body.contains("version 0.0.1"), "{body}");
    }
    let _ = fs::remove_dir_all(hold);
}
