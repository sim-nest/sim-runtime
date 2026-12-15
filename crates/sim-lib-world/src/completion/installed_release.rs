// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Release obligation taken from hashing one installed extract.
//!
//! A sparse-index file or a checksum file does not set `registry_published`.
//! The installer retains one `registry-binding` file observed from crates.io
//! beside the running binary. That file publishes only when a fresh
//! observation matches the archive just verified. A locally computed digest
//! stays unpublished. The extract is `registry/src` beside `bin`, or
//! `cargo-home/registry/src` beside the install root. The compile-time crate
//! directory is not that extract.

use std::io::Read;
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;

use rustix::fs::{FileType, Mode, OFlags, fstat, open};
use rustix::io::Errno;

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use super::ReleaseObligation;

#[path = "installed_release_order.rs"]
mod order;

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
    if name != env!("CARGO_PKG_NAME") || recorded != observed || recorded == package_line_digest() {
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

/// Release row for the running World version in the installer extract.
///
/// Cargo keeps the executable in a directory named `bin`. The extract is
/// `registry/src` beside that prefix, or `cargo-home/registry/src` beside
/// the install root that contains `root/bin`. A binary whose parent
/// directory is not `bin` supplies nothing. Two different extracts supply
/// nothing, and one directory reached twice counts once.
/// `registry_published` is set only when the retained binding
/// and a fresh crates.io observation both match the archive just
/// verified. This does not read the compile-time crate directory.
pub(crate) fn installer_publication() -> Vec<ReleaseObligation> {
    let Some(prefix) = install_prefix() else {
        return Vec::new();
    };
    let Some(extract) = installer_extract(&prefix) else {
        return Vec::new();
    };
    let mut releases = verified_release(&extract);
    releases.retain(|release| release.version == env!("CARGO_PKG_VERSION"));
    carry_binding(releases, &prefix)
}

/// One executable result selects one extract.
///
/// Binding retention uses that directory's version. A later scan must not
/// retain one version and return another path.
pub(crate) fn installed_from_exe(
    exe: &std::io::Result<std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    let prefix = prefix_from_exe(exe)?;
    let extract = installer_extract(&prefix)?;
    retain_selected(&prefix, &extract);
    Some(extract)
}

fn prefix_from_exe(exe: &std::io::Result<std::path::PathBuf>) -> Option<std::path::PathBuf> {
    let path = exe.as_ref().ok()?;
    let bin = path.parent()?;
    if bin.file_name().and_then(|name| name.to_str()) != Some("bin") {
        return None;
    }
    Some(bin.parent()?.to_path_buf())
}

fn install_prefix() -> Option<std::path::PathBuf> {
    prefix_from_exe(&std::env::current_exe())
}

/// Read-only installer lookup for the nested compile. Publication has its own
/// caller, so choosing the compile input performs no registry observation.
pub(crate) fn compile_extract() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe();
    exe.as_ref().ok()?;
    if let Some(prefix) = prefix_from_exe(&exe) {
        installer_extract(&prefix)
    } else {
        Some(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")))
    }
}

pub(crate) fn installer_extract(prefix: &std::path::Path) -> Option<std::path::PathBuf> {
    #[cfg(test)]
    EXTRACT_CALLS.with(|cell| cell.set(cell.get().saturating_add(1)));
    let mut roots = vec![prefix.join("registry").join("src")];
    if let Some(install) = prefix.parent() {
        let split = install.join("cargo-home").join("registry").join("src");
        if split != roots[0] {
            roots.push(split);
        }
    }
    let mut found = None;
    for src in roots {
        for candidate in extracts_named(&src)? {
            if order::same_extract(found.as_deref(), &candidate) {
                continue;
            }
            if found.is_some() {
                return None;
            }
            found = Some(candidate);
        }
    }
    found
}

fn package_label(dir_name: &str) -> Option<&str> {
    let version = dir_name
        .strip_prefix(env!("CARGO_PKG_NAME"))?
        .strip_prefix('-')?;
    version
        .starts_with(|byte: char| byte.is_ascii_digit())
        .then_some(version)
}

fn package_dir(dir_name: &str) -> Option<&str> {
    let version = package_label(dir_name)?;
    order::ranked(version).then_some(version)
}

fn extracts_named(src: &std::path::Path) -> Option<Vec<std::path::PathBuf>> {
    let entries = match std::fs::read_dir(src) {
        Ok(entries) => entries,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                || error.kind() == std::io::ErrorKind::NotADirectory =>
        {
            return Some(Vec::new());
        }
        Err(_) => return None,
    };
    let mut found = Vec::new();
    let mut seen: Vec<(u64, u64, String)> = Vec::new();
    for entry in entries {
        let entry = entry.ok()?;
        let kind = entry.file_type().ok()?;
        if !kind.is_dir() {
            continue;
        }
        let children = std::fs::read_dir(entry.path()).ok()?;
        for child in children {
            let child = child.ok()?;
            let file_name = child.file_name();
            let Some(dir_name) = file_name.to_str() else {
                continue;
            };
            if package_label(dir_name).is_none() {
                continue;
            }
            if !child.file_type().ok()?.is_dir() {
                return None;
            }
            let meta = std::fs::symlink_metadata(child.path()).ok()?;
            if !meta.file_type().is_dir() {
                return None;
            }
            let dev = meta.dev();
            let ino = meta.ino();
            if seen.iter().any(|(prior_dev, prior_ino, prior_name)| {
                *prior_dev == dev && *prior_ino == ino && prior_name != dir_name
            }) {
                return None;
            }
            seen.push((dev, ino, dir_name.to_owned()));
            if package_dir(dir_name).is_some() {
                found.push(child.path());
            }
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
/// and version is refused, as is `registry-binding.tmp`. A newer version
/// replaces an older one. An older version stays. The file mode is `0600`.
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
/// registry observation for the installed extract's name and version.
/// A missing extract writes nothing. A failed observation writes nothing.
#[cfg(test)]
pub(crate) fn retain_at(prefix: &std::path::Path) {
    let Some(extract) = installer_extract(prefix) else {
        return;
    };
    retain_selected(prefix, &extract);
}

fn retain_selected(prefix: &std::path::Path, extract: &std::path::Path) {
    let Some(dir_name) = extract.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let Some(version) = package_dir(dir_name) else {
        return;
    };
    let _ = retain_registry_binding(prefix, env!("CARGO_PKG_NAME"), version);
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
    let held = order::lock_directory(root)?;
    commit_locked(&held, name, version, cksum)
}

fn commit_locked(
    held: &std::os::fd::OwnedFd,
    name: &str,
    version: &str,
    cksum: &str,
) -> Result<(), &'static str> {
    match order::name_kind(held, BINDING_TEMP)? {
        order::NameKind::Missing => {}
        order::NameKind::Directory => return Err("binding exists"),
        order::NameKind::Other => order::unlink_name(held, BINDING_TEMP)?,
    }
    if let Some(reason) = kept_locked(held, name, version) {
        return Err(reason);
    }
    interrupt_parent_check();
    if let Some(reason) = kept_locked(held, name, version) {
        return Err(reason);
    }
    let body = format!("registry crates.io\nname {name}\nversion {version}\ncksum {cksum}\n");
    order::create_exclusive(held, BINDING_TEMP, body.as_bytes())?;
    if order::rename_name(held, BINDING_TEMP, BINDING_FILE).is_err() {
        let _ = order::unlink_name(held, BINDING_TEMP);
        return Err("binding write");
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn plant_binding(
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
    let paths = binding_candidates(prefix);
    match read_binding(&paths[0]) {
        BindingRead::One(binding) => Some(binding),
        BindingRead::Refuse => None,
        BindingRead::Missing => match paths.get(1).map(|path| read_binding(path)) {
            Some(BindingRead::One(binding)) => Some(binding),
            _ => None,
        },
    }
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

fn kept_locked(held: &std::os::fd::OwnedFd, name: &str, version: &str) -> Option<&'static str> {
    match read_binding_at(held, BINDING_FILE) {
        BindingRead::Missing => match open_parent(held) {
            Ok(parent) => parent_decision(&parent, name, version),
            Err(()) => Some("binding root"),
        },
        BindingRead::One(binding)
            if binding.name != name || order::supersedes(version, &binding.version) =>
        {
            None
        }
        _ => Some("binding exists"),
    }
}

fn open_parent(held: &std::os::fd::OwnedFd) -> Result<std::os::fd::OwnedFd, ()> {
    rustix::fs::openat(
        held,
        "..",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| ())
}

fn parent_decision(
    parent: &std::os::fd::OwnedFd,
    name: &str,
    version: &str,
) -> Option<&'static str> {
    match read_binding_at(parent, BINDING_FILE) {
        BindingRead::Refuse => Some("binding exists"),
        BindingRead::One(binding)
            if binding.name == name && !order::supersedes(version, &binding.version) =>
        {
            Some("binding exists")
        }
        _ => None,
    }
}

fn interrupt_parent_check() {
    #[cfg(test)]
    PARENT_INTERRUPT.with(|slot| {
        if let Some(hook) = slot.borrow_mut().take() {
            hook();
        }
    });
}

#[cfg(test)]
thread_local! {
    static PARENT_INTERRUPT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static EXTRACT_CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn take_extract_calls() -> u32 {
    EXTRACT_CALLS.with(|cell| cell.replace(0))
}

#[cfg(test)]
pub(super) fn arm_parent_interrupt(hook: Box<dyn FnOnce()>) {
    PARENT_INTERRUPT.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(test)]
pub(super) fn clear_parent_interrupt() {
    PARENT_INTERRUPT.with(|slot| {
        slot.borrow_mut().take();
    });
}

fn read_binding_at(dir: &std::os::fd::OwnedFd, name: &str) -> BindingRead {
    let fd = match rustix::fs::openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return BindingRead::Missing,
        Err(_) => return BindingRead::Refuse,
    };
    binding_from_fd(fd)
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
    binding_from_fd(fd)
}

fn binding_from_fd(fd: std::os::fd::OwnedFd) -> BindingRead {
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
#[path = "installed_release_rows.rs"]
mod tests;
