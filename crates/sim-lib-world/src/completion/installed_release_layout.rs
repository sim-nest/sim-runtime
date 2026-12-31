// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Layout facts for the installer extract and the binding read.
//!
//! Six observations in this module, `the_installer_retains_the_observed_checksum`,
//! and `crates_io_observations_of_two_versions_differ` flake under whole-suite
//! load. They are the serial-observe target, run with `--ignored` and
//! `--test-threads=1`, filtered by `installed_release` and
//! `crates_io_observations_of_two_versions_differ`.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::Command;

use crate::completion::ReleaseObligation;
use crate::completion::{PUBLISHED_WORLD_FIXTURE as PUBLISHED, observe_registry};

fn obligation(cksum: &str) -> ReleaseObligation {
    ReleaseObligation {
        name: env!("CARGO_PKG_NAME").to_owned(),
        registry_published: false,
        source_release: cksum.to_owned(),
        version: PUBLISHED.to_owned(),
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
#[ignore = "serial-observe"]
fn a_symlink_binding_is_not_the_observed_checksum() {
    let observed = observe_registry(env!("CARGO_PKG_NAME"), PUBLISHED).expect("observe");
    let (hold, prefix) = {
        let hold = crate::converge::native_store::private_hold_dir();
        let prefix = hold.join("prefix");
        fs::create_dir(&prefix).expect("prefix");
        (hold, prefix)
    };
    let body = format!(
        "registry crates.io\nname {}\nversion {}\ncksum {observed}\n",
        env!("CARGO_PKG_NAME"),
        PUBLISHED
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
#[ignore = "serial-observe"]
fn a_previous_version_binding_is_replaced() {
    let name = env!("CARGO_PKG_NAME");
    let version = PUBLISHED;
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
#[ignore = "serial-observe"]
fn a_current_version_plant_is_not_replaced() {
    let name = env!("CARGO_PKG_NAME");
    let version = PUBLISHED;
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
#[ignore = "serial-observe"]
fn an_older_version_does_not_replace_a_newer_binding() {
    let name = env!("CARGO_PKG_NAME");
    let version = PUBLISHED;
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
#[ignore = "serial-observe"]
fn an_active_prefix_binding_hides_a_parent_binding() {
    let name = env!("CARGO_PKG_NAME");
    let version = PUBLISHED;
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

fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

#[test]
fn the_installed_extract_names_the_release_under_proof() {
    let name = env!("CARGO_PKG_NAME");
    let version = "0.0.1";
    assert_ne!(version, env!("CARGO_PKG_VERSION"));
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("root");
    let index = "index.crates.io-test";
    let dir_name = format!("{name}-{version}");
    let extract = prefix.join("registry/src").join(index).join(&dir_name);
    fs::create_dir_all(extract.join("src")).expect("extract");
    let body = b"pub fn installed() {}\n";
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\nfoo = {{ version = \"9.9.9\" }}\n"
    );
    fs::write(extract.join("Cargo.toml"), &manifest).expect("manifest");
    fs::write(extract.join("src/lib.rs"), body).expect("lib");
    let archive = crate::release::crate_pack::gzip_tar(
        name,
        version,
        &[("Cargo.toml", manifest.as_bytes()), ("src/lib.rs", body)],
    );
    let digest = sha256(&archive);
    let files = format!(
        "{{\"files\":{{\"Cargo.toml\":\"{}\",\"src/lib.rs\":\"{}\"}},\"package\":\"{digest}\"}}",
        sha256(manifest.as_bytes()),
        sha256(body)
    );
    fs::write(extract.join(".cargo-checksum.json"), files).expect("checksum");
    let cache = prefix.join("registry/cache").join(index);
    fs::create_dir_all(&cache).expect("cache");
    fs::write(cache.join(format!("{dir_name}.crate")), &archive).expect("crate");
    let found = super::installer_extract(&prefix).expect("one extract");
    assert_eq!(found, extract);
    let rows = super::verified_release(&found);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].version, version);
    assert_eq!(rows[0].source_release, digest);
    assert!(!rows[0].registry_published);
    let other = prefix
        .join("registry/src")
        .join(index)
        .join(format!("{name}-{}", env!("CARGO_PKG_VERSION")));
    fs::create_dir_all(&other).expect("other version");
    assert!(super::installer_extract(&prefix).is_none());
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_current_parent_plant_blocks_a_prefix_binding() {
    let name = env!("CARGO_PKG_NAME");
    let version = PUBLISHED;
    let planted = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let genuine = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("root");
    fs::create_dir(&prefix).expect("prefix");
    super::plant_binding(&hold, name, version, planted).expect("parent");
    let err = super::plant_binding(&prefix, name, version, genuine).expect_err("hidden");
    assert_eq!(err, "binding exists");
    assert!(fs::symlink_metadata(prefix.join("registry-binding")).is_err());
    let binding = super::retained_binding(&prefix).expect("parent selected");
    assert_eq!(binding.cksum, planted);
    let rows = super::carry_binding(vec![obligation(genuine)], &prefix);
    assert!(!rows[0].registry_published);
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_leftover_temp_does_not_stick_the_next_writer() {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let cksum = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("prefix");
    fs::create_dir(&prefix).expect("prefix");
    fs::write(prefix.join("registry-binding.tmp"), b"leftover").expect("temp");
    super::plant_binding(&prefix, name, version, cksum).expect("retry");
    assert!(fs::symlink_metadata(prefix.join("registry-binding.tmp")).is_err());
    let body = fs::read_to_string(prefix.join("registry-binding")).expect("binding");
    assert!(body.contains(&format!("cksum {cksum}")));
    fs::create_dir(prefix.join("registry-binding.tmp")).expect("dir temp");
    let err = super::plant_binding(&prefix, name, "9.0.0", cksum).expect_err("dir");
    assert_eq!(err, "binding exists");
    assert!(prefix.join("registry-binding.tmp").is_dir());
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_replaced_directory_keeps_the_locked_binding() {
    let older = "1111111111111111111111111111111111111111111111111111111111111111";
    let newer = "3333333333333333333333333333333333333333333333333333333333333333";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("prefix");
    fs::create_dir(&prefix).expect("prefix");
    let held = super::order::lock_directory(&prefix).expect("lock");
    let original = hold.join("original");
    fs::rename(&prefix, &original).expect("rename");
    fs::create_dir(&prefix).expect("replacement");
    super::plant_binding(&prefix, env!("CARGO_PKG_NAME"), "9.0.0", newer).expect("newer");
    super::commit_locked(&held, env!("CARGO_PKG_NAME"), "1.0.0", older).expect("locked write");
    let replaced = fs::read_to_string(prefix.join("registry-binding")).expect("new");
    assert!(replaced.contains("version 9.0.0"), "{replaced}");
    assert!(!replaced.contains("version 1.0.0"), "{replaced}");
    let locked = fs::read_to_string(original.join("registry-binding")).expect("old");
    assert!(locked.contains("version 1.0.0"), "{locked}");
    assert!(locked.contains(&format!("cksum {older}")), "{locked}");
    drop(held);
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_moved_lock_still_sees_the_destination_parent() {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let planted = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let genuine = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let hold = crate::converge::native_store::private_hold_dir();
    let source = hold.join("a/root");
    let dest_parent = hold.join("b");
    fs::create_dir_all(&source).expect("source");
    fs::create_dir(&dest_parent).expect("dest");
    super::plant_binding(&dest_parent, name, version, planted).expect("plant");
    let held = super::order::lock_directory(&source).expect("lock");
    let live = dest_parent.join("root");
    fs::rename(&source, &live).expect("move");
    let err = super::commit_locked(&held, name, version, genuine).expect_err("blocked");
    assert_eq!(err, "binding exists");
    assert!(fs::symlink_metadata(live.join("registry-binding")).is_err());
    let body = fs::read_to_string(dest_parent.join("registry-binding")).expect("plant");
    assert!(body.contains(&format!("cksum {planted}")), "{body}");
    assert!(!body.contains(genuine), "{body}");
    drop(held);
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn an_unreadable_parent_binding_blocks_the_prefix_write() {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let planted = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let genuine = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("root");
    fs::create_dir(&prefix).expect("prefix");
    super::plant_binding(&hold, name, version, planted).expect("parent");
    let path = hold.join("registry-binding");
    let _mode = Unreadable::set(&path);
    let err = super::plant_binding(&prefix, name, version, genuine).expect_err("hidden");
    assert_eq!(err, "binding exists");
    assert!(fs::symlink_metadata(prefix.join("registry-binding")).is_err());
    drop(_mode);
    let body = fs::read_to_string(&path).expect("parent");
    assert!(body.contains(&format!("cksum {planted}")), "{body}");
    assert!(!body.contains(genuine), "{body}");
    let _ = fs::remove_dir_all(hold);
}

#[test]
fn a_move_during_the_parent_check_still_blocks() {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let planted = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let genuine = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let hold = crate::converge::native_store::private_hold_dir();
    let source = hold.join("a/root");
    let dest_parent = hold.join("b");
    fs::create_dir_all(&source).expect("source");
    fs::create_dir(&dest_parent).expect("dest");
    super::plant_binding(&dest_parent, name, version, planted).expect("plant");
    let held = super::order::lock_directory(&source).expect("lock");
    let live = dest_parent.join("root");
    let from = source.clone();
    let to = live.clone();
    super::arm_parent_interrupt(Box::new(move || {
        fs::rename(&from, &to).expect("move");
    }));
    let _clear = ClearInterrupt;
    let err = super::commit_locked(&held, name, version, genuine).expect_err("blocked");
    assert_eq!(err, "binding exists");
    assert!(fs::symlink_metadata(live.join("registry-binding")).is_err());
    let body = fs::read_to_string(dest_parent.join("registry-binding")).expect("plant");
    assert!(body.contains(&format!("cksum {planted}")), "{body}");
    assert!(!body.contains(genuine), "{body}");
    drop(held);
    let _ = fs::remove_dir_all(hold);
}

struct ClearInterrupt;

impl Drop for ClearInterrupt {
    fn drop(&mut self) {
        super::clear_parent_interrupt();
    }
}

struct Unreadable<'a> {
    path: &'a std::path::Path,
}

impl<'a> Unreadable<'a> {
    fn set(path: &'a std::path::Path) -> Self {
        let mut perms = fs::metadata(path).expect("mode").permissions();
        perms.set_mode(0o000);
        fs::set_permissions(path, perms).expect("unreadable");
        Self { path }
    }
}

impl Drop for Unreadable<'_> {
    fn drop(&mut self) {
        let mut perms = fs::metadata(self.path).expect("mode").permissions();
        perms.set_mode(0o600);
        let _ = fs::set_permissions(self.path, perms);
    }
}

#[test]
#[ignore = "serial-observe"]
fn one_selection_returns_the_extract_it_binds() {
    let name = env!("CARGO_PKG_NAME");
    let version = PUBLISHED;
    let hold = crate::converge::native_store::private_hold_dir();
    let prefix = hold.join("root");
    let dir_name = format!("{name}-{version}");
    let extract = prefix
        .join("registry/src/index.crates.io-test")
        .join(&dir_name);
    fs::create_dir_all(&extract).expect("extract");
    fs::create_dir_all(prefix.join("bin")).expect("bin");
    let _ = super::take_extract_calls();
    let exe = std::io::Result::Ok(prefix.join("bin/sim"));
    let found = super::installed_from_exe(&exe).expect("extract");
    assert_eq!(super::take_extract_calls(), 1);
    assert_eq!(found, extract);
    let binding = prefix.join("registry-binding");
    let body = fs::read_to_string(&binding).expect("binding");
    assert!(body.contains(&format!("name {name}")), "{body}");
    assert!(body.contains(&format!("version {version}")), "{body}");
    let rows = super::carry_binding(vec![obligation(&observe_line(&body))], &prefix);
    assert!(
        rows[0].registry_published,
        "the selected archive was not credited"
    );
    let planted = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    let _ = fs::remove_file(&binding);
    super::plant_binding(&prefix, name, version, planted).expect("plant");
    let rows = super::carry_binding(vec![obligation(planted)], &prefix);
    assert!(!rows[0].registry_published, "a planted digest published");
    let _ = fs::remove_dir_all(hold);
}

fn observe_line(body: &str) -> String {
    body.lines()
        .find_map(|line| line.strip_prefix("cksum "))
        .expect("cksum")
        .to_owned()
}
