// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installed registry checksum for the crate this process was built from.
//!
//! The installer file stores the checksum it verified. This observation
//! hashes the `.crate` bytes again and hashes each listed file. A success
//! row stores both hashes only when every one of them is that same
//! lowercase digest. A missing file, a different byte, or a path that
//! leaves the extract is a gap. The begin line is not an input.

use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

const MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_FILES: usize = 1024;

struct Parsed {
    package: String,
    files: Vec<(String, String)>,
}

/// Observes the crate directory this binary was compiled from.
///
/// # Errors
/// Returns an error when the succession log cannot retain the row.
pub(crate) fn observe_compiled() -> Result<Datum, crate::WorldError> {
    let datum = record(Path::new(env!("CARGO_MANIFEST_DIR")));
    crate::stage_one::note_if_open(datum)
}

pub(crate) fn record(extract: &Path) -> Datum {
    match verify(extract) {
        Ok(verified) => success(&verified),
        Err(reason) => gap(reason),
    }
}

fn verify(extract: &Path) -> Result<(String, String, String), &'static str> {
    let meta = fs::symlink_metadata(extract).map_err(|_| "absent")?;
    if !meta.file_type().is_dir() {
        return Err("escape");
    }
    let parsed = parse_checksum(&read_file(&extract.join(".cargo-checksum.json"))?)?;
    for (rel, expected) in &parsed.files {
        let bytes = read_listed(&extract.join(rel))?;
        if sha256(&bytes) != *expected {
            return Err("checksum-mismatch");
        }
    }
    let dir_name = extract
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("bound")?;
    let (name, version) = split_name_version(dir_name).ok_or("bound")?;
    let manifest = fs::read_to_string(extract.join("Cargo.toml")).map_err(|_| "absent")?;
    let (manifest_name, manifest_version) = cargo_identity(&manifest).ok_or("bound")?;
    if manifest_name != name || manifest_version != version {
        return Err("checksum-mismatch");
    }
    let index = extract.parent().ok_or("bound")?;
    let src = index.parent().ok_or("bound")?;
    if src.file_name().and_then(|name| name.to_str()) != Some("src") {
        return Err("bound");
    }
    let registry = src.parent().ok_or("bound")?;
    let index_name = index.file_name().ok_or("bound")?;
    let crate_path = registry
        .join("cache")
        .join(index_name)
        .join(format!("{dir_name}.crate"));
    let crate_bytes = match read_file(&crate_path) {
        Err("absent") => return Err("absent"),
        other => other?,
    };
    let observed = sha256(&crate_bytes);
    if observed != parsed.package {
        return Err("checksum-mismatch");
    }
    Ok((name.to_owned(), version.to_owned(), observed))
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

fn success(verified: &(String, String, String)) -> Datum {
    node(
        "release-install-v1",
        vec![
            ("name", verified.0.clone()),
            ("observed-sha256", verified.2.clone()),
            ("recorded-sha256", verified.2.clone()),
            ("version", verified.1.clone()),
        ],
    )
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
        crate_body: &[u8],
        package: &str,
    ) -> PathBuf {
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
        let files = format!(
            "{{\"files\":{{\"Cargo.toml\":\"{}\",\"src/lib.rs\":\"{}\"}},\"package\":\"{package}\"}}",
            sha256(manifest.as_bytes()),
            sha256(file_body)
        );
        fs::write(extract.join(".cargo-checksum.json"), files).unwrap();
        fs::write(
            base.join("registry/cache")
                .join(index)
                .join(format!("{dir_name}.crate")),
            crate_body,
        )
        .unwrap();
        extract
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
        let crate_body = b"crate-bytes-v1";
        let digest = sha256(crate_body);
        let extract = plant(
            "agree",
            "sim-lib-world-0.1.37",
            b"pub fn marker() {}\n",
            crate_body,
            &digest,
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
            "a local plant published the crate"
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
    fn a_local_index_row_does_not_publish() {
        let crate_body = b"crate-bytes-v1";
        let digest = sha256(crate_body);
        let other = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        assert_ne!(digest, other);
        let extract = plant(
            "index-flag",
            "sim-lib-world-0.1.37",
            b"pub fn marker() {}\n",
            crate_body,
            &digest,
        );
        let index = extract
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("index/index.crates.io-test/si/m-");
        fs::create_dir_all(&index).unwrap();
        let index_file = index.join("sim-lib-world");
        fs::write(
            &index_file,
            format!("{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.37\",\"cksum\":\"{other}\"}}\n"),
        )
        .unwrap();
        let different = crate::completion::verified_release(&extract);
        assert_eq!(different[0].source_release, digest);
        assert!(!different[0].registry_published);
        fs::write(
            &index_file,
            format!(
                "{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.36\",\"cksum\":\"{digest}\"}}\n{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.37\",\"cksum\":\"{digest}\"}}\n"
            ),
        )
        .unwrap();
        let matched = crate::completion::verified_release(&extract);
        assert_eq!(matched[0].source_release, digest);
        assert!(
            !matched[0].registry_published,
            "a local index row published the crate"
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
        let extract = plant(
            "changed",
            "sim-lib-world-0.1.37",
            b"pub fn marker() {}\n",
            b"crate-bytes-v1",
            &sha256(b"crate-bytes-other"),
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
        let crate_body = b"crate-bytes-v1";
        let extract = plant(
            "source",
            "sim-lib-world-0.1.37",
            b"pub fn marker() {}\n",
            crate_body,
            &sha256(crate_body),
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
        let row = record(PathBuf::from(env!("CARGO_MANIFEST_DIR")).as_path());
        assert_eq!(text(&row, "reason"), "absent");
        assert!(installed_releases("package sim-lib-world 0.1.37 registry\n").is_empty());
    }

    #[test]
    fn another_package_does_not_become_this_crate() {
        let crate_body = b"widget-bytes";
        let digest = sha256(crate_body);
        let extract = plant(
            "widget",
            "widget-1.0.0",
            b"pub fn widget() {}\n",
            crate_body,
            &digest,
        );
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
}
