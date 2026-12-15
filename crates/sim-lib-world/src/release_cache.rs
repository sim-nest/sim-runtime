// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cache files for one extract reached through more than one registry root.

use std::path::{Path, PathBuf};

use std::os::unix::fs::MetadataExt;

pub(super) fn crate_file(extract: &Path, dir_name: &str) -> Result<PathBuf, &'static str> {
    let mut paths = candidate_paths(extract, dir_name)?;
    if let Ok(real) = std::fs::canonicalize(extract)
        && real.as_path() != extract
        && let Ok(more) = candidate_paths(&real, dir_name)
    {
        for path in more {
            if !paths.iter().any(|have| have == &path) {
                paths.push(path);
            }
        }
    }
    choose(&paths)
}

fn candidate_paths(extract: &Path, dir_name: &str) -> Result<Vec<PathBuf>, &'static str> {
    let index = extract.parent().ok_or("absent")?;
    let src = index.parent().ok_or("absent")?;
    if src.file_name().and_then(|name| name.to_str()) != Some("src") {
        return Err("absent");
    }
    let registry = src.parent().ok_or("absent")?;
    let index_name = index.file_name().ok_or("bound")?;
    let file_name = format!("{dir_name}.crate");
    let mut paths = vec![registry.join("cache").join(index_name).join(&file_name)];
    if let Some(install) = registry.parent().and_then(|prefix| prefix.parent()) {
        let alt = install
            .join("cargo-home")
            .join("registry")
            .join("cache")
            .join(index_name)
            .join(&file_name);
        if alt != paths[0] {
            paths.push(alt);
        }
    }
    push_bin_caches(&mut paths, registry, index_name, &file_name)?;
    Ok(paths)
}

fn push_bin_caches(
    paths: &mut Vec<PathBuf>,
    registry: &Path,
    index_name: &std::ffi::OsStr,
    file_name: &str,
) -> Result<(), &'static str> {
    let Some(parent) = registry.parent() else {
        return Ok(());
    };
    if parent.file_name().and_then(|name| name.to_str()) != Some("cargo-home") {
        return Ok(());
    }
    let Some(install) = parent.parent() else {
        return Ok(());
    };
    let entries = std::fs::read_dir(install).map_err(|_| "bound")?;
    for entry in entries {
        let entry = entry.map_err(|_| "bound")?;
        if entry.file_name() == "cargo-home" {
            continue;
        }
        let bin = entry.path().join("bin");
        let Ok(meta) = std::fs::symlink_metadata(&bin) else {
            continue;
        };
        if !meta.file_type().is_dir() {
            continue;
        }
        let cache = entry
            .path()
            .join("registry")
            .join("cache")
            .join(index_name)
            .join(file_name);
        if !paths.iter().any(|have| have == &cache) {
            paths.push(cache);
        }
    }
    Ok(())
}

fn choose(paths: &[PathBuf]) -> Result<PathBuf, &'static str> {
    let mut chosen: Option<(PathBuf, u64, u64)> = None;
    for path in paths {
        match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("bound"),
            Ok(meta) if !meta.file_type().is_file() => return Err("escape"),
            Ok(meta) => {
                let dev = meta.dev();
                let ino = meta.ino();
                if let Some((_, prior_dev, prior_ino)) = &chosen {
                    if *prior_dev != dev || *prior_ino != ino {
                        return Err("checksum-mismatch");
                    }
                    continue;
                }
                chosen = Some((path.clone(), dev, ino));
            }
        }
    }
    chosen.map(|(path, _, _)| path).ok_or("absent")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;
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

    fn stage(label: &str) -> (PathBuf, PathBuf, String) {
        let name = env!("CARGO_PKG_NAME");
        let version = env!("CARGO_PKG_VERSION");
        let dir_name = format!("{name}-{version}");
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/lc11-release-cache")
            .join(label);
        let _ = fs::remove_dir_all(&base);
        let index = "index.crates.io-test";
        let real = base
            .join("cargo-home/registry/src")
            .join(index)
            .join(&dir_name);
        fs::create_dir_all(real.join("src")).expect("extract");
        let body = b"pub fn installed() {}\n";
        let manifest = format!(
            "[package]\nname = \"{name}\"\nversion = \"{version}\"\n\n[dependencies]\nfoo = {{ version = \"9.9.9\" }}\n"
        );
        fs::write(real.join("Cargo.toml"), &manifest).expect("manifest");
        fs::write(real.join("src/lib.rs"), body).expect("lib");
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
        fs::write(real.join(".cargo-checksum.json"), files).expect("checksum");
        let cache = base.join("cargo-home/registry/cache").join(index);
        fs::create_dir_all(&cache).expect("cache");
        fs::write(cache.join(format!("{dir_name}.crate")), &archive).expect("crate");
        let alias_src = base.join("root/registry/src");
        fs::create_dir_all(alias_src.parent().expect("registry")).expect("root registry");
        symlink(base.join("cargo-home/registry/src"), &alias_src).expect("alias");
        let alias = alias_src.join(index).join(dir_name);
        (base, alias, digest)
    }

    #[test]
    fn the_alias_extract_uses_the_cache_beside_the_real_registry() {
        let (base, alias, digest) = stage("alias");
        let prefix = base.join("root");
        let found = crate::completion::installer_extract(&prefix).expect("one extract");
        assert_eq!(found, alias);
        let rows = crate::completion::verified_release(&found);
        assert_eq!(rows.len(), 1, "the other cache was missed");
        assert_eq!(rows[0].source_release, digest);
        assert!(!rows[0].registry_published);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn two_different_cache_files_for_one_extract_admit_nothing() {
        let (base, alias, _) = stage("split-cache");
        let index = "index.crates.io-test";
        let dir_name = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        let other = base.join("root/registry/cache").join(index);
        fs::create_dir_all(&other).expect("other cache");
        fs::write(other.join(format!("{dir_name}.crate")), b"not-the-archive").expect("other");
        let row = super::super::record(&alias);
        let sim_kernel::Datum::Node { tag, fields } = &row else {
            panic!("node");
        };
        assert_eq!(tag.as_qualified_str(), "world/release-install-gap-v1");
        let reason = fields.iter().find_map(|(symbol, value)| {
            if symbol.as_qualified_str() != "reason" {
                return None;
            }
            let sim_kernel::Datum::String(text) = value else {
                return None;
            };
            Some(text.as_str())
        });
        assert_eq!(reason, Some("checksum-mismatch"));
        assert!(crate::completion::verified_release(&alias).is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn the_cargo_home_extract_uses_the_cache_beside_bin() {
        let (base, _alias, digest) = stage("reverse-cache");
        let index = "index.crates.io-test";
        let dir_name = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        let from = base
            .join("cargo-home/registry/cache")
            .join(index)
            .join(format!("{dir_name}.crate"));
        let cache = base.join("root/registry/cache").join(index);
        fs::create_dir_all(&cache).expect("root cache");
        fs::create_dir_all(base.join("root/bin")).expect("bin");
        fs::rename(&from, cache.join(format!("{dir_name}.crate"))).expect("move");
        let extract = base
            .join("cargo-home/registry/src")
            .join(index)
            .join(&dir_name);
        let rows = crate::completion::verified_release(&extract);
        assert_eq!(rows.len(), 1, "the root cache was missed");
        assert_eq!(rows[0].source_release, digest);
        assert!(!rows[0].registry_published);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_distinct_root_cache_file_conflicts_with_the_cargo_home_archive() {
        let (base, _alias, _) = stage("reverse-conflict");
        let index = "index.crates.io-test";
        let dir_name = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        fs::create_dir_all(base.join("root/bin")).expect("bin");
        let other = base.join("root/registry/cache").join(index);
        fs::create_dir_all(&other).expect("other cache");
        fs::write(other.join(format!("{dir_name}.crate")), b"not-the-archive").expect("other");
        let extract = base
            .join("cargo-home/registry/src")
            .join(index)
            .join(&dir_name);
        let row = super::super::record(&extract);
        let sim_kernel::Datum::Node { tag, fields } = &row else {
            panic!("node");
        };
        assert_eq!(tag.as_qualified_str(), "world/release-install-gap-v1");
        let reason = fields.iter().find_map(|(symbol, value)| {
            if symbol.as_qualified_str() != "reason" {
                return None;
            }
            let sim_kernel::Datum::String(text) = value else {
                return None;
            };
            Some(text.as_str())
        });
        assert_eq!(reason, Some("checksum-mismatch"));
        assert!(crate::completion::verified_release(&extract).is_empty());
        let _ = fs::remove_dir_all(base);
    }
}
