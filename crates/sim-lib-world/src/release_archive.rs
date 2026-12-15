// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bytes inside one `.crate` archive.
//!
//! The archive is the gzip-compressed tar cargo published. Each regular
//! file under the crate directory has to match the extract byte for byte.
//! Installer files written beside the extract are not archive members.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::Path;

use flate2::read::GzDecoder;

const ARCHIVE_LIMIT: usize = 32 * 1024 * 1024;
const MEMBER_LIMIT: u64 = 1_048_576;
const MAX_FILES: usize = 1024;

pub(super) fn verified_members(
    extract: &Path,
    name: &str,
    version: &str,
    crate_bytes: &[u8],
) -> Result<BTreeMap<String, Vec<u8>>, &'static str> {
    if crate_bytes.len() > ARCHIVE_LIMIT {
        return Err("bound");
    }
    let tar = inflate(crate_bytes)?;
    let prefix = format!("{name}-{version}/");
    let archived = tar_files(&tar, &prefix)?;
    let extracted = extract_files(extract)?;
    if archived.is_empty() || archived != extracted {
        return Err("checksum-mismatch");
    }
    Ok(archived)
}

#[cfg(test)]
pub(crate) fn members(
    crate_bytes: &[u8],
    name: &str,
    version: &str,
) -> Result<BTreeMap<String, Vec<u8>>, &'static str> {
    if crate_bytes.len() > ARCHIVE_LIMIT {
        return Err("bound");
    }
    let tar = inflate(crate_bytes)?;
    tar_files(&tar, &format!("{name}-{version}/"))
}

fn inflate(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut decoder = GzDecoder::new(bytes);
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let read = decoder.read(&mut buf).map_err(|_| "checksum-mismatch")?;
        if read == 0 {
            break;
        }
        if out.len().saturating_add(read) > ARCHIVE_LIMIT {
            return Err("bound");
        }
        out.extend_from_slice(&buf[..read]);
    }
    Ok(out)
}

fn tar_files(tar: &[u8], prefix: &str) -> Result<BTreeMap<String, Vec<u8>>, &'static str> {
    let mut files = BTreeMap::new();
    let mut at = 0;
    let mut long_name = None;
    while at + 512 <= tar.len() {
        let header = &tar[at..at + 512];
        if header.iter().all(|byte| *byte == 0) {
            break;
        }
        if !header_checksum(header) {
            return Err("checksum-mismatch");
        }
        let size = octal(&header[124..136])?;
        if size > MEMBER_LIMIT {
            return Err("bound");
        }
        let typeflag = header[156];
        at += 512;
        let data_len = usize::try_from(size).map_err(|_| "bound")?;
        let padded = data_len.saturating_add(511) & !511;
        if at.saturating_add(data_len) > tar.len() || at.saturating_add(padded) > tar.len() {
            return Err("bound");
        }
        let data = &tar[at..at + data_len];
        at += padded;
        if typeflag == b'L' {
            let text = std::str::from_utf8(data).map_err(|_| "bound")?;
            long_name = Some(text.trim_end_matches('\0').to_owned());
            continue;
        }
        let name = match long_name.take() {
            Some(name) => name,
            None => entry_name(header)?,
        };
        match typeflag {
            b'5' => continue,
            b'0' | 0 => {
                let rel = name.strip_prefix(prefix).ok_or("escape")?;
                if !safe_rel(rel) {
                    return Err("escape");
                }
                if files.len() >= MAX_FILES {
                    return Err("bound");
                }
                if files.insert(rel.to_owned(), data.to_vec()).is_some() {
                    return Err("bound");
                }
            }
            _ => return Err("escape"),
        }
    }
    Ok(files)
}

fn header_checksum(header: &[u8]) -> bool {
    let Ok(stored) = octal(&header[148..156]) else {
        return false;
    };
    let mut sum = 0u64;
    for (index, byte) in header.iter().enumerate() {
        if (148..156).contains(&index) {
            sum += u64::from(b' ');
        } else {
            sum += u64::from(*byte);
        }
    }
    sum == stored
}

fn entry_name(header: &[u8]) -> Result<String, &'static str> {
    let name = cstr(&header[0..100])?;
    if header[257..262] == *b"ustar" {
        let prefix = cstr(&header[345..500])?;
        if !prefix.is_empty() {
            return Ok(format!("{prefix}/{name}"));
        }
    }
    Ok(name)
}

fn cstr(field: &[u8]) -> Result<String, &'static str> {
    let end = field
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(field.len());
    let text = std::str::from_utf8(&field[..end]).map_err(|_| "bound")?;
    Ok(text.to_owned())
}

fn octal(field: &[u8]) -> Result<u64, &'static str> {
    let end = field
        .iter()
        .position(|byte| *byte == 0 || *byte == b' ')
        .unwrap_or(field.len());
    if end == 0 {
        return Ok(0);
    }
    let mut value = 0u64;
    for byte in &field[..end] {
        if !byte.is_ascii_digit() || *byte > b'7' {
            return Err("bound");
        }
        value = value
            .checked_mul(8)
            .ok_or("bound")?
            .checked_add(u64::from(*byte - b'0'))
            .ok_or("bound")?;
    }
    Ok(value)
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

fn extract_files(extract: &Path) -> Result<BTreeMap<String, Vec<u8>>, &'static str> {
    let mut files = BTreeMap::new();
    let mut stack = vec![extract.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|_| "bound")?;
        for entry in entries {
            let entry = entry.map_err(|_| "bound")?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(|_| "bound")?;
            if meta.file_type().is_symlink() {
                return Err("escape");
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            if !meta.is_file() {
                return Err("escape");
            }
            let rel = rel_path(extract, &path)?;
            if dir == extract && (rel == ".cargo-checksum.json" || rel == ".cargo-ok") {
                continue;
            }
            if meta.len() > MEMBER_LIMIT || files.len() >= MAX_FILES {
                return Err("bound");
            }
            let bytes = fs::read(&path).map_err(|_| "bound")?;
            if bytes.len() as u64 != meta.len() || bytes.len() as u64 > MEMBER_LIMIT {
                return Err("bound");
            }
            files.insert(rel, bytes);
        }
    }
    Ok(files)
}

fn rel_path(extract: &Path, path: &Path) -> Result<String, &'static str> {
    let rel = path.strip_prefix(extract).map_err(|_| "escape")?;
    let mut out = String::new();
    for component in rel.components() {
        let std::path::Component::Normal(part) = component else {
            return Err("escape");
        };
        let part = part.to_str().ok_or("bound")?;
        if part.is_empty() || part == "." || part == ".." {
            return Err("escape");
        }
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(part);
    }
    if out.is_empty() {
        return Err("escape");
    }
    Ok(out)
}
