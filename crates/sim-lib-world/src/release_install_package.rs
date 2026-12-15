// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Verified installer bytes shared by release observation and the compiler.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{
    archive, cargo_identity, parse_checksum, read_file, read_listed, sha256, sibling_crate,
    split_name_version,
};

#[path = "package_fingerprint.rs"]
mod fingerprint;

pub(super) fn verify(extract: &Path) -> Result<(String, String, String, bool), &'static str> {
    let package = verified_package(extract)?;
    // Publication requires a separate registry observation.
    Ok((package.name, package.version, package.checksum, false))
}

struct Package {
    name: String,
    version: String,
    checksum: String,
    files: BTreeMap<String, Vec<u8>>,
}

/// Read files for the nested compiler only from the package this binary built.
pub(crate) fn compile_inputs(
    extract: &Path,
    fingerprint: &str,
) -> Option<BTreeMap<String, Vec<u8>>> {
    let package = verified_package(extract).ok()?;
    let digest = fingerprint::digest(
        package
            .files
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice())),
    );
    (package.name == env!("CARGO_PKG_NAME")
        && package.version == env!("CARGO_PKG_VERSION")
        && digest == fingerprint)
        .then_some(package.files)
}

fn verified_package(extract: &Path) -> Result<Package, &'static str> {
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
    let files = archive::verified_members(extract, name, version, &crate_bytes)?;
    Ok(Package {
        name: name.into(),
        version: version.into(),
        checksum: observed,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::{compile_inputs, fingerprint};
    use crate::release::install::tests::plant;

    #[test]
    fn compiler_reopens_only_the_source_that_built_the_running_package() {
        let package = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        let source = b"pub fn admitted() {}\n";
        let (root, _) = plant("compile-bound", &package, source, None);
        let manifest = std::fs::read(root.join("Cargo.toml")).unwrap();
        let digest = fingerprint::digest(
            [
                ("Cargo.toml", manifest.as_slice()),
                ("src/lib.rs", source.as_slice()),
            ]
            .into_iter(),
        );
        let files = compile_inputs(&root, &digest).expect("bound source");
        assert_eq!(files["src/lib.rs"], source);

        let (other, _) = plant("compile-different", &package, b"pub fn other() {}\n", None);
        assert!(compile_inputs(&other, &digest).is_none());
        std::fs::write(root.join("src/lib.rs"), b"changed after install").unwrap();
        assert!(compile_inputs(&root, &digest).is_none());
        assert_eq!(files["src/lib.rs"], source);
    }
}
