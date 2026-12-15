// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Cache files for one extract reached through more than one registry root.

use std::path::{Path, PathBuf};

use std::os::unix::fs::MetadataExt;

pub(super) fn crate_file(extract: &Path, dir_name: &str) -> Result<PathBuf, &'static str> {
    let mut paths = Vec::new();
    collect(&mut paths, extract, dir_name)?;
    let real = std::fs::canonicalize(extract).map_err(|_| "bound")?;
    if real.as_path() != extract {
        collect(&mut paths, &real, dir_name)?;
    }
    choose(&paths)
}

fn collect(paths: &mut Vec<PathBuf>, extract: &Path, dir_name: &str) -> Result<(), &'static str> {
    for root in alias_extracts(extract, dir_name)? {
        for path in candidate_paths(&root, dir_name)? {
            if !paths.iter().any(|have| have == &path) {
                paths.push(path);
            }
        }
    }
    Ok(())
}

fn alias_extracts(extract: &Path, dir_name: &str) -> Result<Vec<PathBuf>, &'static str> {
    let mut found = vec![extract.to_path_buf()];
    if let Some(src) = registry_src(extract) {
        push_same_inode(&mut found, &src, dir_name, extract)?;
    }
    for paired in paired_srcs(extract)? {
        push_same_inode(&mut found, &paired, dir_name, extract)?;
    }
    Ok(found)
}

fn registry_src(extract: &Path) -> Option<PathBuf> {
    let src = extract.parent()?.parent()?;
    if src.file_name().and_then(|name| name.to_str()) != Some("src") {
        return None;
    }
    let registry = src.parent()?;
    if registry.file_name().and_then(|name| name.to_str()) != Some("registry") {
        return None;
    }
    Some(src.to_path_buf())
}

fn paired_srcs(extract: &Path) -> Result<Vec<PathBuf>, &'static str> {
    let Some(src) = registry_src(extract) else {
        return Ok(Vec::new());
    };
    let registry = src.parent().ok_or("absent")?;
    let prefix = registry.parent().ok_or("absent")?;
    if prefix.file_name().and_then(|name| name.to_str()) == Some("cargo-home") {
        return sibling_registry_srcs(prefix.parent());
    }
    let Some(install) = prefix.parent() else {
        return Ok(Vec::new());
    };
    let paired = install.join("cargo-home").join("registry").join("src");
    if paired == src {
        Ok(Vec::new())
    } else {
        Ok(vec![paired])
    }
}

fn sibling_registry_srcs(install: Option<&Path>) -> Result<Vec<PathBuf>, &'static str> {
    let Some(install) = install else {
        return Ok(Vec::new());
    };
    let entries = match std::fs::read_dir(install) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("bound"),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|_| "bound")?;
        if entry.file_name() == "cargo-home" || !entry_dir(&entry)? {
            continue;
        }
        let child = entry.path().join("registry").join("src");
        if scan_dir(&child, true)? {
            found.push(child);
        }
    }
    Ok(found)
}

fn entry_dir(entry: &std::fs::DirEntry) -> Result<bool, &'static str> {
    Ok(entry.file_type().map_err(|_| "bound")?.is_dir())
}

fn probe_skips(kind: std::io::ErrorKind) -> bool {
    kind == std::io::ErrorKind::NotFound || kind == std::io::ErrorKind::NotADirectory
}

fn linked_dir(entry: &std::fs::DirEntry) -> Result<bool, &'static str> {
    let kind = entry.file_type().map_err(|_| "bound")?;
    if kind.is_dir() {
        return Ok(true);
    }
    if !kind.is_symlink() {
        return Ok(false);
    }
    match std::fs::metadata(entry.path()) {
        Ok(target) if target.is_dir() => Ok(true),
        Ok(_) => Ok(false),
        Err(error) if probe_skips(error.kind()) => Ok(false),
        Err(_) => Err("bound"),
    }
}

fn scan_dir(path: &Path, follow_symlink: bool) -> Result<bool, &'static str> {
    match std::fs::symlink_metadata(path) {
        Err(error) if probe_skips(error.kind()) => Ok(false),
        Err(_) => Err("bound"),
        Ok(meta) if meta.file_type().is_dir() => Ok(true),
        Ok(meta) if follow_symlink && meta.file_type().is_symlink() => {
            match std::fs::metadata(path) {
                Ok(target) if target.is_dir() => Ok(true),
                Ok(_) => Ok(false),
                Err(error) if probe_skips(error.kind()) => Ok(false),
                Err(_) => Err("bound"),
            }
        }
        Ok(_) => Ok(false),
    }
}

fn push_same_inode(
    found: &mut Vec<PathBuf>,
    src: &Path,
    dir_name: &str,
    identity: &Path,
) -> Result<(), &'static str> {
    let id = std::fs::symlink_metadata(identity).map_err(|_| "bound")?;
    if !id.file_type().is_dir() {
        return Err("bound");
    }
    let entries = match std::fs::read_dir(src) {
        Ok(entries) => entries,
        Err(error) if probe_skips(error.kind()) => return Ok(()),
        Err(_) => return Err("bound"),
    };
    for entry in entries {
        let entry = entry.map_err(|_| "bound")?;
        if !linked_dir(&entry)? {
            continue;
        }
        let package = entry.path().join(dir_name);
        if found.iter().any(|have| have == &package) {
            continue;
        }
        match std::fs::symlink_metadata(&package) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return Err("bound"),
            Ok(meta) if !meta.file_type().is_dir() => continue,
            Ok(meta) if meta.dev() == id.dev() && meta.ino() == id.ino() => found.push(package),
            Ok(_) => {}
        }
    }
    Ok(())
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
    let install = if parent.file_name().and_then(|name| name.to_str()) == Some("cargo-home") {
        parent.parent()
    } else {
        parent.parent().filter(|install| {
            std::fs::symlink_metadata(install.join("cargo-home"))
                .is_ok_and(|meta| meta.file_type().is_dir())
        })
    };
    let Some(install) = install else {
        return Ok(());
    };
    let entries = std::fs::read_dir(install).map_err(|_| "bound")?;
    for entry in entries {
        let entry = entry.map_err(|_| "bound")?;
        if entry.file_name() == "cargo-home" || !entry_dir(&entry)? {
            continue;
        }
        let bin = entry.path().join("bin");
        if !scan_dir(&bin, false)? {
            continue;
        }
        if !scan_dir(&entry.path().join("registry"), false)? {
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
            Err(error) if probe_skips(error.kind()) => {}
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
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::{Path, PathBuf};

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

    #[test]
    fn a_third_bin_sibling_conflicts_with_the_canonical_root() {
        let (base, _alias, _) = stage("third-root");
        let index = "index.crates.io-test";
        let dir_name = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        fs::remove_file(base.join("root/registry/src")).expect("unlink alias");
        fs::rename(
            base.join("cargo-home/registry/src"),
            base.join("root/registry/src"),
        )
        .expect("move src");
        fs::rename(
            base.join("cargo-home/registry/cache"),
            base.join("root/registry/cache"),
        )
        .expect("move cache");
        fs::create_dir_all(base.join("cargo-home/registry")).expect("cargo-home");
        symlink(
            base.join("root/registry/src"),
            base.join("cargo-home/registry/src"),
        )
        .expect("reverse alias");
        fs::create_dir_all(base.join("side/bin")).expect("side bin");
        let side = base.join("side/registry/cache").join(index);
        fs::create_dir_all(&side).expect("side cache");
        fs::write(side.join(format!("{dir_name}.crate")), b"not-the-archive").expect("side");
        let extract = base.join("root/registry/src").join(index).join(&dir_name);
        let found = crate::completion::installer_extract(base.join("root").as_path()).expect("one");
        assert_eq!(found, extract);
        let row = super::super::record(&found);
        assert_eq!(gap_reason(&row), "checksum-mismatch");
        assert!(crate::completion::verified_release(&found).is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_failed_canonical_scan_does_not_keep_the_first_archive() {
        let name = env!("CARGO_PKG_NAME");
        let version = env!("CARGO_PKG_VERSION");
        let dir_name = format!("{name}-{version}");
        let index = "index.crates.io-test";
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/lc11-release-cache/denied-canonical");
        let _ = fs::remove_dir_all(&base);
        let real = base
            .join("other/cargo-home/registry/src")
            .join(index)
            .join(&dir_name);
        fs::create_dir_all(real.join("src")).expect("real");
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
        let link_src = base.join("wrap/registry/src");
        fs::create_dir_all(link_src.parent().expect("registry")).expect("wrap");
        symlink(base.join("other/cargo-home/registry/src"), &link_src).expect("link");
        let cache = base.join("wrap/registry/cache").join(index);
        fs::create_dir_all(&cache).expect("cache");
        fs::write(cache.join(format!("{dir_name}.crate")), &archive).expect("crate");
        let other = base.join("other");
        let _guard = ModeGuard::unlistable(&other);
        let extract = link_src.join(index).join(&dir_name);
        let row = super::super::record(&extract);
        drop(_guard);
        assert_eq!(gap_reason(&row), "bound");
        assert!(!crate::command_steps::render(&row).contains(&digest));
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_regular_file_beside_the_index_keeps_the_extract() {
        let (base, alias, _digest) = stage("index-file");
        fs::write(base.join("cargo-home/registry/src/notes.txt"), b"notes").expect("notes");
        let prefix = base.join("root");
        let found = crate::completion::installer_extract(&prefix).expect("extract");
        assert_eq!(found, alias);
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_regular_file_beside_the_install_root_keeps_the_archive() {
        let (base, _alias, digest) = stage("file-sibling");
        fs::write(base.join("document.txt"), b"document").expect("file");
        let extract = base
            .join("cargo-home/registry/src/index.crates.io-test")
            .join(format!(
                "{}-{}",
                env!("CARGO_PKG_NAME"),
                env!("CARGO_PKG_VERSION")
            ));
        let rows = crate::completion::verified_release(&extract);
        assert_eq!(rows.len(), 1, "a regular file hid the archive");
        assert_eq!(rows[0].source_release, digest);
        assert!(!rows[0].registry_published);
        let _ = fs::remove_dir_all(base);
    }

    fn gap_reason(row: &sim_kernel::Datum) -> String {
        let sim_kernel::Datum::Node { tag, fields } = row else {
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
            Some(text.clone())
        });
        reason.expect("reason")
    }

    struct ModeGuard<'a> {
        path: &'a Path,
    }

    impl<'a> ModeGuard<'a> {
        fn unlistable(path: &'a Path) -> Self {
            let mut perms = fs::metadata(path).expect("mode").permissions();
            perms.set_mode(0o111);
            fs::set_permissions(path, perms).expect("unlistable");
            Self { path }
        }
    }

    impl Drop for ModeGuard<'_> {
        fn drop(&mut self) {
            let mut perms = fs::metadata(self.path).expect("mode").permissions();
            perms.set_mode(0o700);
            let _ = fs::set_permissions(self.path, perms);
        }
    }
}

#[cfg(test)]
#[path = "release_cache_scan.rs"]
mod scan;
