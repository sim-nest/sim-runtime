// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sparse index cache beside one registry extract.
//!
//! The cache file is the one cargo wrote under `registry/index/<index>/.cache`
//! for this extract's index directory. The caller-selected cargo home is
//! not consulted. A parsed row is a local checksum, not registry provenance.

use std::path::Path;

pub(crate) fn local_index_cksum(extract: &Path, name: &str, version: &str) -> Option<String> {
    let index = extract.parent()?;
    let src = index.parent()?;
    if src.file_name().and_then(|label| label.to_str()) != Some("src") {
        return None;
    }
    let registry = src.parent()?;
    let index_name = index.file_name()?;
    let path = registry
        .join("index")
        .join(index_name)
        .join(".cache")
        .join(index_prefix(name));
    cksum_in_file(&path, name, version)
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

pub(crate) fn cksum_in_file(path: &Path, name: &str, version: &str) -> Option<String> {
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
