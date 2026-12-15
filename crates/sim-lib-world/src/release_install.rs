// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installed registry checksum for the crate this process was built from.
//!
//! The observation hashes the sibling `.crate` and compares every extracted
//! file with that archive. The installer file, when it is present, has to
//! name the same archive digest and the same file bytes. A missing installer
//! file still admits the row when that archive matches the extract. A sparse
//! cache row does not mark the crate published. The installer file alone
//! does not mark the row published. A missing archive, a different byte, or
//! a path that leaves the extract is a gap. The begin line is not an input.

use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

#[path = "release_archive.rs"]
mod archive;
#[path = "release_cache.rs"]
mod cache;
#[cfg(test)]
#[path = "release_index.rs"]
mod index;

#[cfg(test)]
pub(crate) use archive::members as archive_members;
#[cfg(test)]
pub(crate) use index::cksum_in_file;
#[cfg(test)]
pub(crate) use index::local_index_cksum;

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_FILES: usize = 1024;

struct Parsed {
    package: String,
    files: Vec<(String, String)>,
}

/// Observes the installed extract when this binary lives in `bin`.
///
/// A harness whose parent directory is not `bin` observes the compile-time
/// crate directory. A `bin` binary with no single installed extract records
/// an absent gap and does not read that directory. A failed `current_exe`
/// lookup records that same gap.
///
/// # Errors
/// Returns an error when the succession log cannot retain the row.
pub(crate) fn observe_compiled() -> Result<Datum, crate::WorldError> {
    crate::completion::retain_installed_binding();
    let installed = crate::completion::installed_extract();
    let datum = command_datum(
        std::env::current_exe().is_ok(),
        crate::completion::command_in_bin(),
        installed.as_deref(),
        Path::new(env!("CARGO_MANIFEST_DIR")),
    );
    crate::stage_one::note_if_open(datum)
}

fn command_datum(known: bool, in_bin: bool, installed: Option<&Path>, manifest: &Path) -> Datum {
    if !known {
        return gap("absent");
    }
    if !in_bin {
        return record(manifest);
    }
    match installed {
        Some(path) => record(path),
        None => gap("absent"),
    }
}

pub(crate) fn record(extract: &Path) -> Datum {
    match verify(extract) {
        Ok(verified) => success(&verified),
        Err(reason) => gap(reason),
    }
}

fn verify(extract: &Path) -> Result<(String, String, String, bool), &'static str> {
    let meta = fs::symlink_metadata(extract).map_err(|_| "absent")?;
    if !meta.file_type().is_dir() {
        return Err("escape");
    }
    let checksum = match read_file(&extract.join(".cargo-checksum.json")) {
        Ok(bytes) => Some(bytes),
        Err("absent") => None,
        Err(other) => return Err(other),
    };
    let dir_name = extract
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("bound")?;
    let crate_bytes = match sibling_crate(extract, dir_name) {
        Ok(path) => match read_file(&path) {
            Ok(bytes) => Some(bytes),
            Err("absent") => None,
            Err(other) => return Err(other),
        },
        Err(reason) => return Err(reason),
    };
    if checksum.is_none() && crate_bytes.is_none() {
        return Err("absent");
    }
    let crate_bytes = crate_bytes.ok_or("absent")?;
    let (name, version) = split_name_version(dir_name).ok_or("bound")?;
    let manifest = fs::read_to_string(extract.join("Cargo.toml")).map_err(|_| "absent")?;
    let (manifest_name, manifest_version) = cargo_identity(&manifest).ok_or("bound")?;
    if manifest_name != name || manifest_version != version {
        return Err("checksum-mismatch");
    }
    let observed = sha256(&crate_bytes);
    if let Some(bytes) = checksum {
        let parsed = parse_checksum(&bytes)?;
        if parsed.package != observed {
            return Err("checksum-mismatch");
        }
        for (rel, expected) in &parsed.files {
            let file_bytes = read_listed(&extract.join(rel))?;
            if sha256(&file_bytes) != *expected {
                return Err("checksum-mismatch");
            }
        }
    }
    archive::matches_extract(extract, name, version, &crate_bytes)?;
    // A sparse-index file beside this extract is not independent registry
    // evidence. The row stays unpublished.
    Ok((name.to_owned(), version.to_owned(), observed, false))
}

fn sibling_crate(extract: &Path, dir_name: &str) -> Result<std::path::PathBuf, &'static str> {
    cache::crate_file(extract, dir_name)
}

fn read_listed(path: &Path) -> Result<Vec<u8>, &'static str> {
    match read_file(path) {
        Err("absent") => Err("checksum-mismatch"),
        other => other,
    }
}

fn read_file(path: &Path) -> Result<Vec<u8>, &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| "absent")?;
    if !meta.file_type().is_file() {
        return Err("escape");
    }
    if meta.len() > MAX_BYTES {
        return Err("bound");
    }
    let bytes = fs::read(path).map_err(|_| "bound")?;
    if bytes.len() as u64 != meta.len() {
        return Err("bound");
    }
    let again = fs::symlink_metadata(path).map_err(|_| "bound")?;
    if !again.file_type().is_file() || again.len() != meta.len() {
        return Err("bound");
    }
    Ok(bytes)
}

fn parse_checksum(bytes: &[u8]) -> Result<Parsed, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "bound")?;
    let text = text.trim();
    if !text.starts_with('{') || !text.ends_with('}') {
        return Err("bound");
    }
    let files_key = "\"files\"";
    let package_key = "\"package\"";
    let files_at = text.find(files_key).ok_or("absent")?;
    let package_at = text.find(package_key).ok_or("absent")?;
    if text.rfind(files_key) != Some(files_at) || text.rfind(package_key) != Some(package_at) {
        return Err("bound");
    }
    let package = hex_after(text, package_at + package_key.len())?.0;
    let files = files_after(text, files_at + files_key.len())?;
    if files.is_empty() {
        return Err("absent");
    }
    Ok(Parsed { package, files })
}

fn files_after(text: &str, at: usize) -> Result<Vec<(String, String)>, &'static str> {
    let bytes = text.as_bytes();
    let at = skip_ws(text, at);
    if bytes.get(at) != Some(&b':') {
        return Err("bound");
    }
    let mut at = skip_ws(text, at + 1);
    if bytes.get(at) != Some(&b'{') {
        return Err("bound");
    }
    at += 1;
    let mut files = Vec::new();
    loop {
        at = skip_ws(text, at);
        if bytes.get(at) == Some(&b'}') {
            return Ok(files);
        }
        if bytes.get(at) != Some(&b'"') {
            return Err("bound");
        }
        let (path, next) = quoted_path(text, at)?;
        if !safe_rel(&path) {
            return Err("escape");
        }
        if files.iter().any(|(have, _)| have == &path) {
            return Err("bound");
        }
        let (hex, next) = hex_after(text, next)?;
        files.push((path, hex));
        if files.len() > MAX_FILES {
            return Err("bound");
        }
        at = skip_ws(text, next);
        if bytes.get(at) == Some(&b',') {
            at += 1;
            continue;
        }
        if bytes.get(at) == Some(&b'}') {
            return Ok(files);
        }
        return Err("bound");
    }
}

fn hex_after(text: &str, at: usize) -> Result<(String, usize), &'static str> {
    let bytes = text.as_bytes();
    let at = skip_ws(text, at);
    if bytes.get(at) != Some(&b':') {
        return Err("bound");
    }
    let at = skip_ws(text, at + 1);
    if bytes.get(at) != Some(&b'"') {
        return Err("bound");
    }
    let start = at + 1;
    let end = start + 64;
    let hex = text.get(start..end).ok_or("bound")?;
    if !is_hex(hex) || bytes.get(end) != Some(&b'"') {
        return Err("bound");
    }
    Ok((hex.to_owned(), end + 1))
}

fn quoted_path(text: &str, at: usize) -> Result<(String, usize), &'static str> {
    let bytes = text.as_bytes();
    if bytes.get(at) != Some(&b'"') {
        return Err("bound");
    }
    let mut end = at + 1;
    while end < bytes.len() && bytes[end] != b'"' {
        if bytes[end] == b'\\' {
            return Err("bound");
        }
        end += 1;
    }
    if end >= bytes.len() {
        return Err("bound");
    }
    let path = text.get(at + 1..end).ok_or("bound")?;
    Ok((path.to_owned(), end + 1))
}

fn skip_ws(text: &str, mut at: usize) -> usize {
    let bytes = text.as_bytes();
    while bytes.get(at).is_some_and(|byte| byte.is_ascii_whitespace()) {
        at += 1;
    }
    at
}

fn safe_rel(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && !rel.contains('\\')
        && !rel.contains('\0')
        && rel
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn split_name_version(dir: &str) -> Option<(&str, &str)> {
    let (name, version) = dir.rsplit_once('-')?;
    if name.is_empty() || !version.starts_with(|byte: char| byte.is_ascii_digit()) {
        return None;
    }
    if version
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        Some((name, version))
    } else {
        None
    }
}

fn cargo_identity(text: &str) -> Option<(String, String)> {
    let mut name = None;
    let mut version = None;
    let mut in_package = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }
        if !in_package {
            continue;
        }
        if let Some(rest) = line.strip_prefix("name = \"") {
            let value = rest.strip_suffix('"')?;
            if name.replace(value.to_owned()).is_some() {
                return None;
            }
        } else if let Some(rest) = line.strip_prefix("version = \"") {
            let value = rest.strip_suffix('"')?;
            if version.replace(value.to_owned()).is_some() {
                return None;
            }
        }
    }
    Some((name?, version?))
}

fn is_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn sha256(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn success(verified: &(String, String, String, bool)) -> Datum {
    let mut fields = vec![
        ("name", verified.0.clone()),
        ("observed-sha256", verified.2.clone()),
        ("recorded-sha256", verified.2.clone()),
        ("version", verified.1.clone()),
    ];
    if verified.3 {
        fields.push(("index-cksum", verified.2.clone()));
    }
    node("release-install-v1", fields)
}

fn gap(reason: &str) -> Datum {
    node(
        "release-install-gap-v1",
        vec![("reason", reason.to_owned())],
    )
}

fn node(tag: &str, fields: Vec<(&str, String)>) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", tag),
        fields: fields
            .into_iter()
            .map(|(name, value)| (Symbol::new(name), Datum::String(value)))
            .collect(),
    }
}

#[cfg(test)]
#[path = "release_crate_pack.rs"]
pub(crate) mod crate_pack;

#[cfg(test)]
#[path = "release_install_root.rs"]
mod command_root;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::record;
    use super::sha256;
    use crate::command_steps::render;
    use crate::completion::installed_releases;

    fn plant(
        label: &str,
        dir_name: &str,
        file_body: &[u8],
        package: Option<&str>,
    ) -> (PathBuf, String) {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/lc11-release-install")
            .join(label);
        let _ = fs::remove_dir_all(&base);
        let index = "index.crates.io-test";
        let extract = base.join("registry/src").join(index).join(dir_name);
        fs::create_dir_all(extract.join("src")).unwrap();
        fs::create_dir_all(base.join("registry/cache").join(index)).unwrap();
        let (name, version) = dir_name.rsplit_once('-').unwrap();
        let manifest = format!(
            "[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\nfoo = {{ version = \"9.9.9\" }}\n"
        );
        fs::write(extract.join("Cargo.toml"), &manifest).unwrap();
        fs::write(extract.join("src/lib.rs"), file_body).unwrap();
        let archive = super::crate_pack::gzip_tar(
            name,
            version,
            &[
                ("Cargo.toml", manifest.as_bytes()),
                ("src/lib.rs", file_body),
            ],
        );
        let digest = sha256(&archive);
        let package_hash = package.unwrap_or(digest.as_str());
        let files = format!(
            "{{\"files\":{{\"Cargo.toml\":\"{}\",\"src/lib.rs\":\"{}\"}},\"package\":\"{package_hash}\"}}",
            sha256(manifest.as_bytes()),
            sha256(file_body)
        );
        fs::write(extract.join(".cargo-checksum.json"), files).unwrap();
        fs::write(
            base.join("registry/cache")
                .join(index)
                .join(format!("{dir_name}.crate")),
            &archive,
        )
        .unwrap();
        (extract, digest)
    }

    fn text(record: &sim_kernel::Datum, name: &str) -> String {
        let sim_kernel::Datum::Node { fields, .. } = record else {
            panic!("node");
        };
        fields
            .iter()
            .find_map(|(symbol, value)| {
                if symbol.as_qualified_str() != name {
                    return None;
                }
                let sim_kernel::Datum::String(text) = value else {
                    return None;
                };
                Some(text.clone())
            })
            .expect(name)
    }

    #[test]
    fn agreeing_crate_bytes_keep_the_installer_checksum() {
        let (extract, digest) = plant(
            "agree",
            "sim-lib-world-0.1.37",
            b"pub fn marker() {}\n",
            None,
        );
        let row = record(&extract);
        assert_eq!(text(&row, "name"), "sim-lib-world");
        assert_eq!(text(&row, "version"), "0.1.37");
        assert_eq!(text(&row, "recorded-sha256"), digest);
        assert_eq!(text(&row, "observed-sha256"), digest);
        let again = record(&extract);
        let log = format!("{}\n{}\n", render(&row), render(&again));
        assert!(
            installed_releases(&log).is_empty(),
            "copied rows published the crate"
        );
        let releases = crate::completion::verified_release(&extract);
        assert_eq!(releases.len(), 1);
        assert_eq!(releases[0].name, "sim-lib-world");
        assert_eq!(releases[0].version, "0.1.37");
        assert!(
            !releases[0].registry_published,
            "a checksum file published a crate the index did not name"
        );
        assert_eq!(releases[0].source_release, digest);
        let _ = fs::remove_dir_all(
            extract
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap(),
        );
    }

    #[test]
    fn a_matching_local_index_does_not_publish() {
        let other = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let (extract, digest) = plant(
            "index-flag",
            "sim-lib-world-0.1.37",
            b"pub fn marker() {}\n",
            None,
        );
        assert_ne!(digest, other);
        let index = extract
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("index/index.crates.io-test/.cache/si/m-");
        fs::create_dir_all(&index).unwrap();
        let index_file = index.join("sim-lib-world");
        fs::write(&index_file, nul_cache("0.1.37", other)).unwrap();
        let different = crate::completion::verified_release(&extract);
        assert_eq!(different[0].source_release, digest);
        assert!(
            !different[0].registry_published,
            "a checksum file published while the index named another digest"
        );
        fs::write(&index_file, nul_cache("0.1.37", &digest)).unwrap();
        assert_eq!(
            crate::release::local_index_cksum(&extract, "sim-lib-world", "0.1.37").as_deref(),
            Some(digest.as_str()),
            "the production cache path did not yield the planted row"
        );
        let bound = crate::completion::verified_release(&extract);
        assert!(
            !bound[0].registry_published,
            "a matching local index published the crate"
        );
        fs::remove_file(extract.join(".cargo-checksum.json")).unwrap();
        let matched = crate::completion::verified_release(&extract);
        assert_eq!(matched[0].source_release, digest);
        assert!(
            !matched[0].registry_published,
            "a matching local index published the crate"
        );
        fs::write(
            &index_file,
            format!("{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.37\",\"cksum\":\"{digest}\"}}\n"),
        )
        .unwrap();
        assert!(
            crate::release::local_index_cksum(&extract, "sim-lib-world", "0.1.37").is_none(),
            "a newline file was accepted as the sparse cache"
        );
        let bare = crate::completion::verified_release(&extract);
        assert_eq!(
            bare.len(),
            1,
            "a matching archive without a cache row was absent"
        );
        assert_eq!(bare[0].source_release, digest);
        assert!(
            !bare[0].registry_published,
            "a missing cache row published the crate"
        );
        let _ = fs::remove_dir_all(
            extract
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap(),
        );
    }

    #[test]
    fn a_changed_crate_file_is_not_the_recorded_checksum() {
        let (extract, _digest) = plant(
            "changed",
            "sim-lib-world-0.1.37",
            b"pub fn marker() {}\n",
            Some(&sha256(b"crate-bytes-other")),
        );
        let row = record(&extract);
        assert_eq!(row_tag(&row), "world/release-install-gap-v1");
        assert_eq!(text(&row, "reason"), "checksum-mismatch");
        assert!(installed_releases(&render(&row)).is_empty());
        let _ = fs::remove_dir_all(
            extract
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap(),
        );
    }

    #[test]
    fn a_changed_source_file_is_not_the_recorded_checksum() {
        let (extract, _digest) = plant(
            "source",
            "sim-lib-world-0.1.37",
            b"pub fn marker() {}\n",
            None,
        );
        fs::write(extract.join("src/lib.rs"), b"changed\n").unwrap();
        let row = record(&extract);
        assert_eq!(text(&row, "reason"), "checksum-mismatch");
        let _ = fs::remove_dir_all(
            extract
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap(),
        );
    }

    #[test]
    fn a_checkout_without_the_installer_file_supplies_nothing() {
        let extract = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let row = record(extract.as_path());
        assert_eq!(text(&row, "reason"), "absent");
        assert!(installed_releases("package sim-lib-world 0.1.37 registry\n").is_empty());
        let releases = crate::completion::verified_release(extract.as_path());
        assert!(releases.is_empty());
        let gaps = crate::completion::release_claim_gaps(&releases);
        assert!(
            gaps.iter()
                .any(|gap| gap.claim == 21 && gap.reason == "release-missing"),
            "a checkout without the installer file cleared claim 21"
        );
    }

    #[test]
    fn another_package_does_not_become_this_crate() {
        let (extract, _digest) = plant("widget", "widget-1.0.0", b"pub fn widget() {}\n", None);
        let row = record(&extract);
        assert_eq!(text(&row, "name"), "widget");
        let log = format!("{}\n{}\n", render(&row), render(&row));
        assert!(installed_releases(&log).is_empty());
        let _ = fs::remove_dir_all(
            extract
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap(),
        );
    }

    #[test]
    fn a_dependency_version_is_not_the_package_version() {
        let package = "\
[package]
name = \"sim-lib-world\"
version = \"0.1.37\"

[dependencies]
foo = { version = \"9.9.9\" }
";
        assert_eq!(
            super::cargo_identity(package),
            Some(("sim-lib-world".to_owned(), "0.1.37".to_owned()))
        );
        let duplicated = "\
[package]
name = \"sim-lib-world\"
version = \"0.1.37\"
version = \"0.1.38\"
";
        assert!(super::cargo_identity(duplicated).is_none());
    }

    fn row_tag(record: &sim_kernel::Datum) -> String {
        let sim_kernel::Datum::Node { tag, .. } = record else {
            panic!("node");
        };
        tag.as_qualified_str().to_owned()
    }

    fn nul_cache(version: &str, cksum: &str) -> Vec<u8> {
        let mut bytes = b"\x03\x02\x00\x00\x00etag: \"unit\"\0".to_vec();
        bytes.extend(version.as_bytes());
        bytes.push(0);
        let json =
            format!("{{\"name\":\"sim-lib-world\",\"vers\":\"{version}\",\"cksum\":\"{cksum}\"}}");
        bytes.extend(json.as_bytes());
        bytes.push(0);
        bytes
    }

    #[path = "release_install_bind_tests.rs"]
    mod bind;
}
