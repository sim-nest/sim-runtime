// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cache scans that stay bound, and same-inode indexes that stay distinct.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

fn sha256(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn dir_name() -> String {
    format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"))
}

fn work(label: &str) -> PathBuf {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/lc11-release-cache")
        .join(label);
    let _ = fs::remove_dir_all(&base);
    base
}

struct Plant {
    pkg: PathBuf,
    archive: Vec<u8>,
    digest: String,
}

fn plant_pkg(index_dir: &Path) -> Plant {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let pkg = index_dir.join(dir_name());
    fs::create_dir_all(pkg.join("src")).expect("extract");
    let body = b"pub fn installed() {}\n";
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\nfoo = {{ version = \"9.9.9\" }}\n"
    );
    fs::write(pkg.join("Cargo.toml"), &manifest).expect("manifest");
    fs::write(pkg.join("src/lib.rs"), body).expect("lib");
    let archive = super::super::crate_pack::gzip_tar(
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
    fs::write(pkg.join(".cargo-checksum.json"), files).expect("checksum");
    Plant {
        pkg,
        archive,
        digest,
    }
}

fn cache_file(index_dir: &Path) -> PathBuf {
    let index_name = index_dir.file_name().expect("index");
    let registry = index_dir.parent().expect("src").parent().expect("registry");
    registry
        .join("cache")
        .join(index_name)
        .join(format!("{}.crate", dir_name()))
}

fn write_cache(index_dir: &Path, bytes: &[u8]) {
    let path = cache_file(index_dir);
    fs::create_dir_all(path.parent().expect("cache")).expect("cache dir");
    fs::write(path, bytes).expect("crate");
}

fn reason(row: &sim_kernel::Datum) -> String {
    let sim_kernel::Datum::Node { tag, fields } = row else {
        panic!("node");
    };
    assert_eq!(tag.as_qualified_str(), "world/release-install-gap-v1");
    let text = fields.iter().find_map(|(symbol, value)| {
        if symbol.as_qualified_str() != "reason" {
            return None;
        }
        let sim_kernel::Datum::String(text) = value else {
            return None;
        };
        Some(text.clone())
    });
    text.expect("reason")
}

struct Clean(PathBuf);

impl Drop for Clean {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Mode<'a> {
    path: &'a Path,
}

impl<'a> Mode<'a> {
    fn set(path: &'a Path, mode: u32) -> Self {
        let mut perms = fs::metadata(path).expect("mode").permissions();
        perms.set_mode(mode);
        fs::set_permissions(path, perms).expect("chmod");
        Self { path }
    }
}

impl Drop for Mode<'_> {
    fn drop(&mut self) {
        let mut perms = fs::metadata(self.path).expect("mode").permissions();
        perms.set_mode(0o700);
        let _ = fs::set_permissions(self.path, perms);
    }
}

#[test]
fn a_denied_sibling_bin_is_bound() {
    let base = work("denied-bin");
    let _clean = Clean(base.clone());
    fs::create_dir_all(base.join("cargo-home")).expect("cargo-home");
    fs::create_dir_all(base.join("root/bin")).expect("bin");
    let index = base.join("root/registry/src/index-a");
    let plant = plant_pkg(&index);
    write_cache(&index, &plant.archive);
    let blocked = base.join("blocked");
    fs::create_dir(&blocked).expect("blocked");
    let _mode = Mode::set(&blocked, 0o644);
    let row = super::super::record(&plant.pkg);
    assert_eq!(reason(&row), "bound");
    assert!(crate::completion::verified_release(&plant.pkg).is_empty());
    let rendered = crate::command_steps::render(&row);
    assert!(!rendered.contains(&plant.digest), "{rendered}");
}

#[test]
fn a_canonicalize_failure_does_not_keep_the_first_archive() {
    let base = work("hidden-canonical");
    let _clean = Clean(base.clone());
    let real_index = base.join("other/cargo-home/registry/src/index-a");
    let plant = plant_pkg(&real_index);
    let link_src = base.join("wrap/registry/src");
    fs::create_dir_all(link_src.parent().expect("registry")).expect("wrap");
    std::os::unix::fs::symlink(base.join("other/cargo-home/registry/src"), &link_src)
        .expect("link");
    let link_index = link_src.join("index-a");
    write_cache(&link_index, &plant.archive);
    let extract = link_index.join(dir_name());
    let other = base.join("other");
    let _mode = Mode::set(&other, 0o000);
    let found = super::crate_file(&extract, &dir_name());
    assert_eq!(found, Err("bound"));
    let row = super::super::record(&extract);
    let rendered = crate::command_steps::render(&row);
    assert!(!rendered.contains("world/release-install-v1"), "{rendered}");
    assert!(!rendered.contains(&plant.digest), "{rendered}");
}

#[test]
fn a_bind_mounted_index_keeps_every_cache() {
    if std::env::var_os("SIM_WORLD_BIND_INNER").is_some() {
        check_bind_mounts();
        println!("BIND_ALIAS_OK");
        return;
    }
    let base = work("bind-alias");
    let _clean = Clean(base.clone());
    let sibling_kept = base.join("sibling/root/registry/src/index-a");
    let sibling_alias = base.join("sibling/root/registry/src/index-b");
    let sibling = plant_pkg(&sibling_kept);
    fs::create_dir_all(sibling_alias.join(dir_name())).expect("sibling mount");
    write_cache(&sibling_kept, &sibling.archive);
    write_cache(&sibling_alias, b"not-the-archive");
    let cross_kept = base.join("cross/root/registry/src/index-a");
    let cross_alias = base.join("cross/cargo-home/registry/src/index-b");
    let cross = plant_pkg(&cross_kept);
    fs::create_dir_all(cross_alias.join(dir_name())).expect("cross mount");
    write_cache(&cross_kept, &cross.archive);
    write_cache(&cross_alias, b"not-the-archive");
    let exe = std::env::current_exe().expect("exe");
    let filter = format!(
        "{}::a_bind_mounted_index_keeps_every_cache",
        module_path!()
            .strip_prefix("sim_lib_world::")
            .expect("crate prefix")
    );
    let output = Command::new("bwrap")
        .args([
            "--die-with-parent",
            "--unshare-user",
            "--uid",
            "0",
            "--gid",
            "0",
            "--bind",
            "/",
            "/",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--bind",
        ])
        .arg(&sibling.pkg)
        .arg(sibling_alias.join(dir_name()))
        .arg("--bind")
        .arg(&cross.pkg)
        .arg(cross_alias.join(dir_name()))
        .arg("--")
        .arg(exe)
        .arg("--exact")
        .arg(filter)
        .arg("--nocapture")
        .env("SIM_WORLD_BIND_INNER", "1")
        .env("SIM_WORLD_BIND_BASE", &base)
        .env_remove("SIM_WORLD_NATIVE_DIR")
        .output()
        .expect("bwrap");
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{text}");
    assert!(text.contains("BIND_ALIAS_OK"), "{text}");
}

fn check_bind_mounts() {
    let base = PathBuf::from(std::env::var("SIM_WORLD_BIND_BASE").expect("base"));
    conflict(
        &base
            .join("sibling/root/registry/src/index-a")
            .join(dir_name()),
        &base
            .join("sibling/root/registry/src/index-b")
            .join(dir_name()),
    );
    let kept = base
        .join("cross/root/registry/src/index-a")
        .join(dir_name());
    conflict(
        &kept,
        &base
            .join("cross/cargo-home/registry/src/index-b")
            .join(dir_name()),
    );
    let found = crate::completion::installer_extract(base.join("cross/root").as_path())
        .expect("one extract");
    assert_eq!(found, kept);
    assert!(crate::completion::verified_release(&found).is_empty());
}

#[test]
fn a_symlinked_registry_src_keeps_the_second_index() {
    if std::env::var_os("SIM_WORLD_SYMLINK_INNER").is_some() {
        let base = PathBuf::from(std::env::var("SIM_WORLD_BIND_BASE").expect("base"));
        let kept = base
            .join("cargo-home/registry/src/index-a")
            .join(dir_name());
        let alias = base.join("sibling/registry/src/index-b").join(dir_name());
        conflict(&kept, &alias);
        println!("BIND_SYMLINK_OK");
        return;
    }
    let base = work("symlink-src");
    let _clean = Clean(base.clone());
    let kept_index = base.join("cargo-home/registry/src/index-a");
    let plant = plant_pkg(&kept_index);
    write_cache(&kept_index, &plant.archive);
    fs::create_dir_all(base.join("sibling/bin")).expect("bin");
    let linked = base.join("linked-src/index-b");
    fs::create_dir_all(linked.join(dir_name())).expect("alias dir");
    let src = base.join("sibling/registry/src");
    fs::create_dir_all(src.parent().expect("registry")).expect("registry");
    std::os::unix::fs::symlink(base.join("linked-src"), &src).expect("src link");
    write_cache(&src.join("index-b"), b"not-the-archive");
    let filter = format!(
        "{}::a_symlinked_registry_src_keeps_the_second_index",
        module_path!()
            .strip_prefix("sim_lib_world::")
            .expect("crate prefix")
    );
    let output = bind_child(
        &plant.pkg,
        &linked.join(dir_name()),
        &base,
        &filter,
        "SIM_WORLD_SYMLINK_INNER",
    );
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{text}");
    assert!(text.contains("BIND_SYMLINK_OK"), "{text}");
}

#[test]
fn two_version_names_on_one_inode_supply_nothing() {
    if std::env::var_os("SIM_WORLD_VERSION_INNER").is_some() {
        let base = PathBuf::from(std::env::var("SIM_WORLD_BIND_BASE").expect("base"));
        let name = env!("CARGO_PKG_NAME");
        let index = base.join("root/registry/src/index");
        let current = index.join(dir_name());
        let older = index.join(format!("{name}-0.0.1"));
        let left = fs::symlink_metadata(&current).expect("current");
        let right = fs::symlink_metadata(&older).expect("older");
        assert_eq!(left.dev(), right.dev());
        assert_eq!(left.ino(), right.ino());
        assert_ne!(current.file_name(), older.file_name());
        let prefix = base.join("root");
        assert!(crate::completion::installer_extract(&prefix).is_none());
        crate::completion::retain_at(&prefix);
        assert!(fs::symlink_metadata(prefix.join("registry-binding")).is_err());
        println!("BIND_VERSION_OK");
        return;
    }
    let base = work("two-version");
    let _clean = Clean(base.clone());
    let name = env!("CARGO_PKG_NAME");
    let index = base.join("root/registry/src/index");
    let current = index.join(dir_name());
    let older = index.join(format!("{name}-0.0.1"));
    fs::create_dir_all(&current).expect("current");
    fs::create_dir_all(&older).expect("older");
    let filter = format!(
        "{}::two_version_names_on_one_inode_supply_nothing",
        module_path!()
            .strip_prefix("sim_lib_world::")
            .expect("crate prefix")
    );
    let output = bind_child(&current, &older, &base, &filter, "SIM_WORLD_VERSION_INNER");
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{text}");
    assert!(text.contains("BIND_VERSION_OK"), "{text}");
}

#[test]
fn a_file_named_cargo_home_keeps_the_root_archive() {
    let base = work("cargo-home-file");
    let _clean = Clean(base.clone());
    let index = base.join("root/registry/src/index.crates.io-test");
    let plant = plant_pkg(&index);
    write_cache(&index, &plant.archive);
    fs::write(base.join("cargo-home"), b"not-a-home").expect("file");
    let found = crate::completion::installer_extract(base.join("root").as_path()).expect("extract");
    assert_eq!(found, plant.pkg);
    let rows = crate::completion::verified_release(&found);
    assert_eq!(rows.len(), 1, "the file hid the archive");
    assert_eq!(rows[0].source_release, plant.digest);
    assert_eq!(rows[0].version, env!("CARGO_PKG_VERSION"));
    assert!(!rows[0].registry_published);
    let gaps = crate::completion::release_claim_gaps(&rows);
    assert!(gaps.iter().all(|gap| gap.reason != "release-missing"));
}

#[test]
fn a_registry_file_beside_a_real_bin_keeps_the_archive() {
    let base = work("registry-file");
    let _clean = Clean(base.clone());
    let index = base.join("cargo-home/registry/src/index.crates.io-test");
    let plant = plant_pkg(&index);
    write_cache(&index, &plant.archive);
    fs::create_dir_all(base.join("side/bin")).expect("bin");
    fs::write(base.join("side/registry"), b"not-a-registry").expect("registry");
    let rows = crate::completion::verified_release(&plant.pkg);
    assert_eq!(rows.len(), 1, "the sibling file discarded the archive");
    assert_eq!(rows[0].source_release, plant.digest);
    assert_eq!(rows[0].name, env!("CARGO_PKG_NAME"));
    assert!(!rows[0].registry_published);
    let gaps = crate::completion::release_claim_gaps(&rows);
    assert!(gaps.iter().all(|gap| gap.reason != "release-missing"));
}

#[test]
fn a_linked_index_name_keeps_the_conflicting_archive() {
    let base = work("linked-index");
    let _clean = Clean(base.clone());
    let src = base.join("cargo-home/registry/src");
    let index_a = src.join("index-a");
    let plant = plant_pkg(&index_a);
    write_cache(&index_a, &plant.archive);
    let index_b = src.join("index-b");
    std::os::unix::fs::symlink(&index_a, &index_b).expect("index link");
    write_cache(&index_b, b"not-the-archive");
    let row = super::super::record(&plant.pkg);
    assert_eq!(reason(&row), "checksum-mismatch");
    assert!(crate::completion::verified_release(&plant.pkg).is_empty());
}

#[test]
fn a_prerelease_name_on_one_inode_supplies_nothing() {
    if std::env::var_os("SIM_WORLD_PRERELEASE_INNER").is_some() {
        let base = PathBuf::from(std::env::var("SIM_WORLD_BIND_BASE").expect("base"));
        let name = env!("CARGO_PKG_NAME");
        let index = base.join("root/registry/src/index");
        let current = index.join(dir_name());
        let preview = index.join(format!("{name}-0.1.38-rc.1"));
        let left = fs::symlink_metadata(&current).expect("current");
        let right = fs::symlink_metadata(&preview).expect("preview");
        assert_eq!(left.dev(), right.dev());
        assert_eq!(left.ino(), right.ino());
        assert_ne!(current.file_name(), preview.file_name());
        let prefix = base.join("root");
        assert!(crate::completion::installer_extract(&prefix).is_none());
        crate::completion::retain_at(&prefix);
        assert!(fs::symlink_metadata(prefix.join("registry-binding")).is_err());
        println!("BIND_PRERELEASE_OK");
        return;
    }
    let base = work("prerelease-inode");
    let _clean = Clean(base.clone());
    let name = env!("CARGO_PKG_NAME");
    let index = base.join("root/registry/src/index");
    let current = index.join(dir_name());
    let preview = index.join(format!("{name}-0.1.38-rc.1"));
    fs::create_dir_all(&current).expect("current");
    fs::create_dir_all(&preview).expect("preview");
    let filter = format!(
        "{}::a_prerelease_name_on_one_inode_supplies_nothing",
        module_path!()
            .strip_prefix("sim_lib_world::")
            .expect("crate prefix")
    );
    let output = bind_child(
        &current,
        &preview,
        &base,
        &filter,
        "SIM_WORLD_PRERELEASE_INNER",
    );
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{text}");
    assert!(text.contains("BIND_PRERELEASE_OK"), "{text}");
}

fn bind_child(
    source: &Path,
    dest: &Path,
    base: &Path,
    filter: &str,
    flag: &str,
) -> std::process::Output {
    let exe = std::env::current_exe().expect("exe");
    Command::new("bwrap")
        .args([
            "--die-with-parent",
            "--unshare-user",
            "--uid",
            "0",
            "--gid",
            "0",
            "--bind",
            "/",
            "/",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--bind",
        ])
        .arg(source)
        .arg(dest)
        .arg("--")
        .arg(exe)
        .arg("--exact")
        .arg(filter)
        .arg("--nocapture")
        .env(flag, "1")
        .env("SIM_WORLD_BIND_BASE", base)
        .env_remove("SIM_WORLD_NATIVE_DIR")
        .output()
        .expect("bwrap")
}

fn conflict(kept: &Path, alias: &Path) {
    let left = fs::symlink_metadata(kept).expect("kept");
    let right = fs::symlink_metadata(alias).expect("alias");
    assert!(left.file_type().is_dir() && right.file_type().is_dir());
    assert_eq!(left.dev(), right.dev());
    assert_eq!(left.ino(), right.ino());
    let row = super::super::record(kept);
    assert_eq!(reason(&row), "checksum-mismatch");
    assert!(crate::completion::verified_release(kept).is_empty());
}
