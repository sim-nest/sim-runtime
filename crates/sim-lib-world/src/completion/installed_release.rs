// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Release obligation taken from hashing one installed extract.
//!
//! The install command compares the archive with the extracted files.
//! This module admits that checksum only for the extract it just hashed.
//! A sparse-index file beside the extract is not publication evidence.
//! A checksum file alone does not set `registry_published`. A matching
//! local index row does not set it either. The installer retains one
//! `registry-binding` file whose checksum it observed from crates.io.
//! The release-install command writes that file beside the running
//! binary. That file sets `registry_published` only when a fresh
//! observation of the same name and version returns that checksum and
//! the checksum is the archive this process just verified. A file
//! written with a locally computed digest stays unpublished. Rows copied into a completion
//! document do not set it either.
//! A digest of the compiled package line is not that checksum. The extract
//! `sim prove complete` hashes is `registry/src` beside a binary that lives
//! in a directory named `bin`, or `cargo-home/registry/src` beside the
//! install root. The compile-time crate directory is not that extract.

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::OpenOptionsExt;

use rustix::fs::{FileType, Mode, OFlags, fstat, open};
use rustix::io::Errno;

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
        registry_published: index_cksum_matches(fields, &recorded),
        source_release: recorded,
        version,
        order: 0,
    }]
}

fn index_cksum_matches(fields: &[(Symbol, Datum)], recorded: &str) -> bool {
    text(fields, "index-cksum").as_deref() == Some(recorded)
}

/// Release row for the installer extract beside this running binary.
///
/// Cargo keeps the executable in a directory named `bin`. The extract is
/// `registry/src` beside that prefix, or `cargo-home/registry/src` beside
/// the install root that contains `root/bin`. A binary whose parent
/// directory is not `bin` supplies nothing. Two matching extracts supply
/// nothing. `registry_published` is set only when the retained binding
/// and a fresh crates.io observation both match the archive just
/// verified. This does not read the compile-time crate directory.
pub(crate) fn installer_publication() -> Vec<ReleaseObligation> {
    let Some(prefix) = install_prefix() else {
        return Vec::new();
    };
    let Some(extract) = installer_extract(&prefix) else {
        return Vec::new();
    };
    carry_binding(verified_release(&extract), &prefix)
}

fn install_prefix() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let bin = exe.parent()?;
    if bin.file_name().and_then(|name| name.to_str()) != Some("bin") {
        return None;
    }
    Some(bin.parent()?.to_path_buf())
}

fn installer_extract(prefix: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut roots = vec![prefix.join("registry").join("src")];
    if let Some(install) = prefix.parent() {
        let split = install.join("cargo-home").join("registry").join("src");
        if split != roots[0] {
            roots.push(split);
        }
    }
    let wanted = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let mut found = None;
    for src in roots {
        for candidate in extracts_named(&src, &wanted)? {
            if found.is_some() {
                return None;
            }
            found = Some(candidate);
        }
    }
    found
}

fn extracts_named(src: &std::path::Path, wanted: &str) -> Option<Vec<std::path::PathBuf>> {
    let entries = match std::fs::read_dir(src) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.ok()?;
        if !entry.file_type().ok()?.is_dir() {
            return None;
        }
        let candidate = entry.path().join(wanted);
        match std::fs::symlink_metadata(&candidate) {
            Ok(meta) if meta.file_type().is_dir() => found.push(candidate),
            Ok(_) => return None,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(found)
}

/// Submitted release rows do not publish a crate.
pub(crate) fn installed_releases(log: &str) -> Vec<ReleaseObligation> {
    let _submitted = log;
    Vec::new()
}

/// Retains the crates.io checksum for `name` at `version`.
///
/// The checksum is the registry observation, not a caller input. This
/// function does not hash an archive. An existing binding for this name
/// and version is refused, as is `registry-binding.tmp`. A binding for
/// another version is replaced. The file mode is `0600`.
/// `sim prove complete` reads the file and does not write it. A failed
/// observation writes nothing.
pub(crate) fn retain_registry_binding(
    root: &std::path::Path,
    name: &str,
    version: &str,
) -> Result<(), &'static str> {
    if !binding_token(name) || !binding_token(version) {
        return Err("binding token");
    }
    let cksum = super::registry_observe::observe(name, version).ok_or("binding observe")?;
    store_binding(root, name, version, &cksum)
}

/// Writes the crates.io checksum beside the binary this process is running.
///
/// The binary's parent directory is named `bin`. The checksum is the
/// registry observation for this crate's name and version. A failed
/// observation writes nothing.
pub(crate) fn retain_installed_binding() {
    let Some(prefix) = install_prefix() else {
        return;
    };
    let _ = retain_registry_binding(
        prefix.as_path(),
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
    );
}

fn store_binding(
    root: &std::path::Path,
    name: &str,
    version: &str,
    cksum: &str,
) -> Result<(), &'static str> {
    if !binding_token(name) || !binding_token(version) || !is_cksum(cksum) {
        return Err("binding token");
    }
    let meta = std::fs::symlink_metadata(root).map_err(|_| "binding root")?;
    if !meta.file_type().is_dir() {
        return Err("binding root");
    }
    let dest = root.join(BINDING_FILE);
    let temp = root.join(BINDING_TEMP);
    if metadata_present(&temp) {
        return Err("binding exists");
    }
    if let Some(reason) = kept_binding(&dest, name, version) {
        return Err(reason);
    }
    let body = format!("registry crates.io\nname {name}\nversion {version}\ncksum {cksum}\n");
    write_binding(&temp, body.as_bytes())?;
    if std::fs::rename(&temp, &dest).is_err() {
        let _ = std::fs::remove_file(&temp);
        return Err("binding write");
    }
    Ok(())
}

#[cfg(test)]
fn plant_binding(
    root: &std::path::Path,
    name: &str,
    version: &str,
    cksum: &str,
) -> Result<(), &'static str> {
    store_binding(root, name, version, cksum)
}

const BINDING_FILE: &str = "registry-binding";
const BINDING_TEMP: &str = "registry-binding.tmp";
const BINDING_LIMIT: u64 = 512;

struct RegistryBinding {
    name: String,
    version: String,
    cksum: String,
}

enum BindingRead {
    Missing,
    Refuse,
    One(RegistryBinding),
}

fn carry_binding(
    mut rows: Vec<ReleaseObligation>,
    prefix: &std::path::Path,
) -> Vec<ReleaseObligation> {
    let binding = retained_binding(prefix);
    let observed = observed_for(&rows, binding.as_ref());
    for row in &mut rows {
        row.registry_published = authenticates(row, binding.as_ref(), observed.as_deref());
    }
    rows
}

fn observed_for(rows: &[ReleaseObligation], binding: Option<&RegistryBinding>) -> Option<String> {
    let binding = binding?;
    let matches_archive = rows.iter().any(|row| {
        row.name == binding.name
            && row.version == binding.version
            && row.source_release == binding.cksum
    });
    if !matches_archive {
        return None;
    }
    super::registry_observe::observe(&binding.name, &binding.version)
}

fn authenticates(
    row: &ReleaseObligation,
    binding: Option<&RegistryBinding>,
    observed: Option<&str>,
) -> bool {
    let Some(binding) = binding else {
        return false;
    };
    let Some(observed) = observed else {
        return false;
    };
    is_cksum(observed)
        && row.name == binding.name
        && row.version == binding.version
        && row.source_release == binding.cksum
        && binding.cksum == observed
}

fn retained_binding(prefix: &std::path::Path) -> Option<RegistryBinding> {
    let mut found = None;
    for path in binding_candidates(prefix) {
        match read_binding(&path) {
            BindingRead::Missing => {}
            BindingRead::One(binding) => {
                if found.is_some() {
                    return None;
                }
                found = Some(binding);
            }
            BindingRead::Refuse => return None,
        }
    }
    found
}

fn binding_candidates(prefix: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut paths = vec![prefix.join(BINDING_FILE)];
    if let Some(parent) = prefix.parent() {
        let parent_path = parent.join(BINDING_FILE);
        if parent_path != paths[0] {
            paths.push(parent_path);
        }
    }
    paths
}

fn kept_binding(dest: &std::path::Path, name: &str, version: &str) -> Option<&'static str> {
    if !metadata_present(dest) {
        return None;
    }
    match read_binding(dest) {
        BindingRead::One(binding) if binding.name != name || binding.version != version => None,
        _ => Some("binding exists"),
    }
}

fn read_binding(path: &std::path::Path) -> BindingRead {
    let fd = match open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return BindingRead::Missing,
        Err(_) => return BindingRead::Refuse,
    };
    let stat = match fstat(&fd) {
        Ok(stat) => stat,
        Err(_) => return BindingRead::Refuse,
    };
    if !FileType::from_raw_mode(stat.st_mode).is_file() || stat.st_size < 0 {
        return BindingRead::Refuse;
    }
    let size = stat.st_size as u64;
    if size > BINDING_LIMIT {
        return BindingRead::Refuse;
    }
    let mut file = std::fs::File::from(fd);
    let mut bytes = vec![0u8; size as usize];
    if file.read_exact(&mut bytes).is_err() {
        return BindingRead::Refuse;
    }
    let again = match fstat(file.as_fd()) {
        Ok(stat) => stat,
        Err(_) => return BindingRead::Refuse,
    };
    if again.st_size < 0
        || again.st_size as u64 != size
        || !FileType::from_raw_mode(again.st_mode).is_file()
    {
        return BindingRead::Refuse;
    }
    parse_binding(&bytes).map_or(BindingRead::Refuse, BindingRead::One)
}

fn parse_binding(bytes: &[u8]) -> Option<RegistryBinding> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.split('\n');
    let registry = lines.next()?;
    let name = name_line(lines.next()?)?;
    let version = version_line(lines.next()?)?;
    let cksum = cksum_line(lines.next()?)?;
    let tail = lines.next()?;
    if lines.next().is_some() || !tail.is_empty() || registry != "registry crates.io" {
        return None;
    }
    if !binding_token(name) || !binding_token(version) || !is_cksum(cksum) {
        return None;
    }
    Some(RegistryBinding {
        name: name.to_owned(),
        version: version.to_owned(),
        cksum: cksum.to_owned(),
    })
}

fn name_line(line: &str) -> Option<&str> {
    line.strip_prefix("name ")
}

fn version_line(line: &str) -> Option<&str> {
    line.strip_prefix("version ")
}

fn cksum_line(line: &str) -> Option<&str> {
    line.strip_prefix("cksum ")
}

fn binding_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 64
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
}

fn is_cksum(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn metadata_present(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

fn write_binding(path: &std::path::Path, bytes: &[u8]) -> Result<(), &'static str> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|_| "binding write")?;
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        let _ = std::fs::remove_file(path);
        return Err("binding write");
    }
    Ok(())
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
    is_cksum(&text).then_some(text)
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
#[path = "installed_release_layout.rs"]
mod installed_release_layout;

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
            crate::release::cksum_in_file(&path, "sim-lib-world", "0.1.37").as_deref(),
            Some(selected)
        );
        assert_eq!(
            crate::release::cksum_in_file(&path, "sim-lib-world", "0.1.36").as_deref(),
            Some(older)
        );
        let lines = format!(
            "{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.36\",\"cksum\":\"{older}\"}}\n{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.37\",\"cksum\":\"{selected}\"}}\n"
        );
        std::fs::write(&path, lines).unwrap();
        assert!(crate::release::cksum_in_file(&path, "sim-lib-world", "0.1.37").is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn obligation(cksum: &str) -> crate::completion::ReleaseObligation {
        crate::completion::ReleaseObligation {
            name: "sim-lib-world".to_owned(),
            registry_published: false,
            source_release: cksum.to_owned(),
            version: "0.1.37".to_owned(),
            order: 0,
        }
    }

    fn nested_prefix() -> (std::path::PathBuf, std::path::PathBuf) {
        let hold = crate::converge::native_store::private_hold_dir();
        let prefix = hold.join("prefix");
        std::fs::create_dir(&prefix).expect("prefix");
        (hold, prefix)
    }

    #[test]
    fn a_planted_binding_does_not_publish_without_the_registry() {
        use std::os::unix::fs::PermissionsExt;
        let cksum = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        let (hold, prefix) = nested_prefix();
        assert_eq!(
            super::plant_binding(&prefix, "sim lib", "0.1.37", cksum),
            Err("binding token")
        );
        super::plant_binding(&prefix, "sim-lib-world", "0.1.37", cksum).expect("plant");
        let mode = std::fs::symlink_metadata(prefix.join("registry-binding"))
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let planted = super::carry_binding(vec![obligation(cksum)], &prefix);
        assert!(!planted[0].registry_published);
        let gaps = crate::completion::release_claim_gaps(&planted);
        assert!(
            gaps.iter()
                .any(|gap| gap.claim == 21 && gap.reason == "unpublished-git-source:sim-lib-world")
        );
        let binding = super::retained_binding(&prefix);
        assert!(super::authenticates(
            &obligation(cksum),
            binding.as_ref(),
            Some(cksum)
        ));
        assert!(!super::authenticates(
            &obligation(cksum),
            binding.as_ref(),
            Some(other)
        ));
        assert!(!super::authenticates(
            &obligation(cksum),
            binding.as_ref(),
            None
        ));
        assert!(!super::authenticates(
            &obligation(other),
            binding.as_ref(),
            Some(cksum)
        ));
        assert_eq!(
            super::plant_binding(&prefix, "sim-lib-world", "0.1.37", other),
            Err("binding exists")
        );
        std::fs::remove_file(prefix.join("registry-binding")).expect("remove");
        super::plant_binding(&prefix, "sim-lib-world", "0.1.37", other).expect("other");
        let unpublished = super::carry_binding(vec![obligation(cksum)], &prefix);
        assert!(!unpublished[0].registry_published);
        let _ = std::fs::remove_dir_all(hold);
    }

    #[test]
    fn the_installer_retains_the_observed_checksum() {
        let local = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let (hold, prefix) = nested_prefix();
        assert_eq!(
            super::retain_registry_binding(&prefix, "sim lib", "0.1.37"),
            Err("binding token")
        );
        super::retain_registry_binding(&prefix, "sim-lib-world", "0.1.37").expect("retain");
        let binding = super::retained_binding(&prefix).expect("retained");
        assert_eq!(binding.name, "sim-lib-world");
        assert_eq!(binding.version, "0.1.37");
        assert_ne!(binding.cksum, local);
        assert_eq!(
            super::retain_registry_binding(&prefix, "sim-lib-world", "0.1.37"),
            Err("binding exists")
        );
        let published = super::carry_binding(vec![obligation(&binding.cksum)], &prefix);
        assert!(published[0].registry_published);
        let gaps = crate::completion::release_claim_gaps(&published);
        assert!(
            gaps.iter()
                .all(|gap| gap.reason != "unpublished-git-source:sim-lib-world")
        );
        let planted = super::carry_binding(vec![obligation(local)], &prefix);
        assert!(!planted[0].registry_published);
        let _ = std::fs::remove_dir_all(hold);
    }

    #[test]
    fn two_bindings_or_a_symlink_stay_unpublished() {
        use std::os::unix::fs::symlink;
        let cksum = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let (hold, prefix) = nested_prefix();
        super::plant_binding(&prefix, "sim-lib-world", "0.1.37", cksum).expect("child");
        super::plant_binding(&hold, "sim-lib-world", "0.1.37", cksum).expect("parent");
        let doubled = super::carry_binding(vec![obligation(cksum)], &prefix);
        assert!(!doubled[0].registry_published);
        std::fs::remove_file(prefix.join("registry-binding")).expect("child binding");
        std::fs::remove_file(hold.join("registry-binding")).expect("parent binding");
        let real = hold.join("binding-body");
        std::fs::write(
            &real,
            format!("registry crates.io\nname sim-lib-world\nversion 0.1.37\ncksum {cksum}\n"),
        )
        .expect("body");
        symlink(&real, prefix.join("registry-binding")).expect("symlink");
        let linked = super::carry_binding(vec![obligation(cksum)], &prefix);
        assert!(!linked[0].registry_published);
        let _ = std::fs::remove_dir_all(hold);
    }
}
