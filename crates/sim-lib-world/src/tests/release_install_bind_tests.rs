// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Archive binding and a missing installer file.

use std::fs;

#[test]
fn a_rewritten_file_list_does_not_replace_the_archive() {
    let (extract, digest) = super::plant(
        "archive-bind",
        "sim-lib-world-0.1.37",
        b"pub fn marker() {}\n",
        None,
    );
    let body = b"changed-source\n";
    fs::write(extract.join("src/lib.rs"), body).unwrap();
    let manifest = fs::read_to_string(extract.join("Cargo.toml")).unwrap();
    let files = format!(
        "{{\"files\":{{\"Cargo.toml\":\"{}\",\"src/lib.rs\":\"{}\"}},\"package\":\"{digest}\"}}",
        super::sha256(manifest.as_bytes()),
        super::sha256(body)
    );
    fs::write(extract.join(".cargo-checksum.json"), files).unwrap();
    let row = super::record(&extract);
    assert_eq!(super::text(&row, "reason"), "checksum-mismatch");
    let _ = fs::remove_dir_all(base_of(&extract));
}

#[test]
fn a_missing_installer_file_still_hashes_the_authenticated_crate() {
    let (extract, digest) = super::plant(
        "cache-auth",
        "sim-lib-world-0.1.37",
        b"pub fn marker() {}\n",
        None,
    );
    fs::remove_file(extract.join(".cargo-checksum.json")).unwrap();
    let admitted = super::record(&extract);
    assert_eq!(super::text(&admitted, "recorded-sha256"), digest);
    assert_eq!(super::text(&admitted, "observed-sha256"), digest);
    let index = extract
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("index/index.crates.io-test/.cache/si/m-");
    fs::create_dir_all(&index).unwrap();
    fs::write(
        index.join("sim-lib-world"),
        super::nul_cache("0.1.37", &digest),
    )
    .unwrap();
    let row = super::record(&extract);
    assert_eq!(super::text(&row, "recorded-sha256"), digest);
    assert_eq!(super::text(&row, "observed-sha256"), digest);
    let releases = crate::completion::verified_release(&extract);
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].source_release, digest);
    assert!(
        !releases[0].registry_published,
        "a local index row published"
    );
    let gaps = crate::completion::release_claim_gaps(&releases);
    assert!(
        gaps.iter()
            .any(|gap| gap.reason == "unpublished-git-source:sim-lib-world"),
        "a local index row cleared the unpublished gap"
    );
    let _ = fs::remove_dir_all(base_of(&extract));
}

#[test]
fn an_installer_file_without_an_index_stays_unpublished() {
    let (extract, digest) = super::plant(
        "installer-claim",
        "sim-lib-world-0.1.37",
        b"pub fn marker() {}\n",
        None,
    );
    let releases = crate::completion::verified_release(&extract);
    assert_eq!(releases.len(), 1);
    assert_eq!(releases[0].name, "sim-lib-world");
    assert_eq!(releases[0].source_release, digest);
    assert!(!releases[0].registry_published);
    let gaps = crate::completion::release_claim_gaps(&releases);
    assert!(
        gaps.iter()
            .any(|gap| { gap.claim == 21 && gap.reason == "unpublished-git-source:sim-lib-world" }),
        "a checksum file without an index cleared claim 21"
    );
    let copied = super::record(&extract);
    assert!(
        crate::completion::installed_releases(&crate::command_steps::render(&copied)).is_empty()
    );
    let _ = fs::remove_dir_all(base_of(&extract));
}

fn base_of(extract: &std::path::Path) -> std::path::PathBuf {
    extract
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}
