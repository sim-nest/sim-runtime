// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Release obligation taken from hashing one installed extract.
//!
//! The install command compares the installer file with a later hash of
//! the `.crate` bytes. This module admits that checksum only for the
//! extract it just hashed. Rows copied into a completion document do not
//! set `registry_published`. A digest of the compiled package line is not
//! that checksum.

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use super::ReleaseObligation;

/// Checksum of an extract this process just hashed, or nothing.
pub(crate) fn verified_release(extract: &std::path::Path) -> Vec<ReleaseObligation> {
    let datum = crate::release::record(extract);
    let Some(fields) = node_fields(&datum, "world/release-install-v1") else {
        return Vec::new();
    };
    let Some(name) = text(fields, "name") else {
        return Vec::new();
    };
    let Some(version) = text(fields, "version") else {
        return Vec::new();
    };
    let Some(recorded) = hash_field(fields, "recorded-sha256") else {
        return Vec::new();
    };
    let Some(observed) = hash_field(fields, "observed-sha256") else {
        return Vec::new();
    };
    if name != env!("CARGO_PKG_NAME")
        || version != env!("CARGO_PKG_VERSION")
        || recorded != observed
        || recorded == package_line_digest()
    {
        return Vec::new();
    }
    vec![ReleaseObligation {
        name: name.clone(),
        registry_published: registry_cksum(&name, &version).as_deref() == Some(recorded.as_str()),
        source_release: recorded,
        version,
        order: 0,
    }]
}

/// Registry checksum for `name` at `version` in the cargo sparse cache.
///
/// The installer digest is a local observation. Publication comes from
/// the cargo index cache already on this machine. A file written beside
/// the extract is not that cache. Two disagreeing caches leave no
/// checksum. A missing cache leaves no checksum.
fn registry_cksum(name: &str, version: &str) -> Option<String> {
    let cargo_home = std::env::var_os("CARGO_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".cargo"))
        })?;
    let index_root = cargo_home.join("registry").join("index");
    let prefix = index_prefix(name);
    let mut found = None;
    for entry in std::fs::read_dir(&index_root).ok()? {
        let Ok(entry) = entry else {
            continue;
        };
        let Some(label) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !label.starts_with("index.crates.io-") {
            continue;
        }
        let Some(cksum) = cksum_in_file(&entry.path().join(".cache").join(&prefix), name, version)
        else {
            continue;
        };
        match &found {
            None => found = Some(cksum),
            Some(prior) if prior != &cksum => return None,
            Some(_) => {}
        }
    }
    found
}

fn index_prefix(name: &str) -> String {
    match name.len() {
        0 => String::new(),
        1 => format!("1/{name}"),
        2 => format!("2/{name}"),
        3 => format!("3/{}/{name}", &name[..1]),
        _ => format!("{}/{}/{name}", &name[..2], &name[2..4]),
    }
}

fn cksum_in_file(path: &std::path::Path, name: &str, version: &str) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.len() > 1_048_576 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 1_048_576 || !bytes.starts_with(b"\x03\x02\x00\x00\x00") {
        return None;
    }
    let parts: Vec<&[u8]> = bytes[5..].split(|byte| *byte == 0).collect();
    let mut found = None;
    let mut index = 1;
    while index + 1 < parts.len() {
        let json = std::str::from_utf8(parts[index + 1]).ok()?;
        index += 2;
        if !json.starts_with('{') {
            continue;
        }
        if json_string(json, "name") != Some(name) || json_string(json, "vers") != Some(version) {
            continue;
        }
        let cksum = json_string(json, "cksum")?;
        if !is_hex64(cksum) {
            return None;
        }
        if found.replace(cksum.to_owned()).is_some() {
            return None;
        }
    }
    found
}

fn json_string<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let pattern = format!("\"{key}\"");
    let at = line.find(&pattern)?;
    let rest = line[at + pattern.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    if rest[..end].contains('\\') {
        return None;
    }
    Some(&rest[..end])
}

fn is_hex64(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Submitted release rows do not publish a crate.
pub(crate) fn installed_releases(log: &str) -> Vec<ReleaseObligation> {
    let _submitted = log;
    Vec::new()
}

fn package_line_digest() -> String {
    sha256(crate::evidence::release_claim::compiled_package_line().as_bytes())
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

fn hash_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    let text = text(fields, name)?;
    if text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        Some(text)
    } else {
        None
    }
}

fn text(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        let Datum::String(text) = value else {
            return None;
        };
        if found.replace(text.clone()).is_some() {
            return None;
        }
    }
    found
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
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
            let json = format!(
                "{{\"name\":\"sim-lib-world\",\"vers\":\"{version}\",\"cksum\":\"{cksum}\"}}"
            );
            bytes.extend(json.as_bytes());
            bytes.push(0);
        }
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(
            super::cksum_in_file(&path, "sim-lib-world", "0.1.37").as_deref(),
            Some(selected)
        );
        assert_eq!(
            super::cksum_in_file(&path, "sim-lib-world", "0.1.36").as_deref(),
            Some(older)
        );
        let lines = format!(
            "{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.36\",\"cksum\":\"{older}\"}}\n{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.37\",\"cksum\":\"{selected}\"}}\n"
        );
        std::fs::write(&path, lines).unwrap();
        assert!(super::cksum_in_file(&path, "sim-lib-world", "0.1.37").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
