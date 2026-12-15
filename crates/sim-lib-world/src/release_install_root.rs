// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The installed command does not report the build-time archive.

use std::fs;
use std::path::PathBuf;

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

fn stage(label: &str) -> (PathBuf, String) {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let dir_name = format!("{name}-{version}");
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/lc11-release-root")
        .join(label);
    let _ = fs::remove_dir_all(&base);
    let extract = base.join(&dir_name);
    fs::create_dir_all(extract.join("src")).expect("extract");
    let body = b"pub fn installed() {}\n";
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\nfoo = {{ version = \"9.9.9\" }}\n"
    );
    fs::write(extract.join("Cargo.toml"), &manifest).expect("manifest");
    fs::write(extract.join("src/lib.rs"), body).expect("lib");
    let archive = super::crate_pack::gzip_tar(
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
    let index = "index.crates.io-test";
    let cache = base.join("registry/cache").join(index);
    fs::create_dir_all(&cache).expect("cache");
    fs::write(cache.join(format!("{dir_name}.crate")), &archive).expect("crate");
    let placed = base.join("registry/src").join(index).join(&dir_name);
    fs::create_dir_all(placed.parent().expect("index")).expect("src");
    fs::rename(&extract, &placed).expect("place");
    (placed, digest)
}

#[test]
fn an_unresolved_install_does_not_read_a_readable_extract() {
    let (extract, digest) = stage("command");
    let read = super::record(&extract);
    let rendered = crate::command_steps::render(&read);
    assert!(rendered.contains("world/release-install-v1"), "{rendered}");
    assert!(rendered.contains(&digest), "{rendered}");
    let blocked = super::place::command_datum(true, true, None, &extract);
    let gap = crate::command_steps::render(&blocked);
    assert!(gap.contains("world/release-install-gap-v1"), "{gap}");
    assert!(gap.contains("absent"), "{gap}");
    assert!(!gap.contains(&digest), "{gap}");
    let harness = super::place::command_datum(true, false, None, &extract);
    let harness_text = crate::command_steps::render(&harness);
    assert!(harness_text.contains(&digest), "{harness_text}");
    let unknown = super::place::command_datum(false, false, None, &extract);
    let unknown_text = crate::command_steps::render(&unknown);
    assert!(
        unknown_text.contains("world/release-install-gap-v1"),
        "{unknown_text}"
    );
    assert!(unknown_text.contains("absent"), "{unknown_text}");
    assert!(!unknown_text.contains(&digest), "{unknown_text}");
    let failed = super::place::command_from_exe(
        &Err(std::io::Error::other("lookup")),
        Some(&extract),
        &extract,
    );
    let failed_text = crate::command_steps::render(&failed);
    assert!(
        failed_text.contains("world/release-install-gap-v1"),
        "{failed_text}"
    );
    assert!(failed_text.contains("absent"), "{failed_text}");
    assert!(!failed_text.contains(&digest), "{failed_text}");
    let outside = extract.join("harness").join("sim-lib-world");
    let one_harness = super::place::command_from_exe(&Ok(outside), None, &extract);
    let one_harness_text = crate::command_steps::render(&one_harness);
    assert!(one_harness_text.contains(&digest), "{one_harness_text}");
    let inside = extract.join("bin").join("sim");
    let one_bin = super::place::command_from_exe(&Ok(inside), None, &extract);
    let one_bin_text = crate::command_steps::render(&one_bin);
    assert!(one_bin_text.contains("absent"), "{one_bin_text}");
    assert!(!one_bin_text.contains(&digest), "{one_bin_text}");
    let _ = fs::remove_dir_all(
        extract
            .parent()
            .expect("index")
            .parent()
            .expect("src")
            .parent()
            .expect("registry")
            .parent()
            .expect("base"),
    );
}

#[test]
fn one_executable_result_selects_the_extract_and_the_gap() {
    let failed = super::place::compiled_from(&Err(std::io::Error::other("lookup"))).expect("gap");
    let failed_text = crate::command_steps::render(&failed);
    assert!(
        failed_text.contains("world/release-install-gap-v1"),
        "{failed_text}"
    );
    assert!(failed_text.contains("absent"), "{failed_text}");
    assert!(
        !failed_text.contains("world/release-install-v1"),
        "{failed_text}"
    );
    let (base, digest) = planted_prefix("one-lookup");
    let exe = Ok(base.join("bin").join("sim"));
    let row = super::place::compiled_from(&exe).expect("row");
    let text = crate::command_steps::render(&row);
    assert!(text.contains("world/release-install-v1"), "{text}");
    assert!(text.contains(&digest), "{text}");
    let _ = fs::remove_dir_all(base);
}

fn planted_prefix(label: &str) -> (PathBuf, String) {
    let name = env!("CARGO_PKG_NAME");
    let version = env!("CARGO_PKG_VERSION");
    let dir_name = format!("{name}-{version}");
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/lc11-release-root")
        .join(label);
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.join("bin")).expect("bin");
    let index = base.join("registry/src/index.crates.io-test");
    let extract = index.join(&dir_name);
    fs::create_dir_all(extract.join("src")).expect("extract");
    let body = b"pub fn installed() {}\n";
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\nfoo = {{ version = \"9.9.9\" }}\n"
    );
    fs::write(extract.join("Cargo.toml"), &manifest).expect("manifest");
    fs::write(extract.join("src/lib.rs"), body).expect("lib");
    let archive = super::crate_pack::gzip_tar(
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
    let cache = base.join("registry/cache/index.crates.io-test");
    fs::create_dir_all(&cache).expect("cache");
    fs::write(cache.join(format!("{dir_name}.crate")), archive).expect("crate");
    (base, digest)
}
