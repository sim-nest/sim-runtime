// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Git and package reads for one disclosure decision.
//!
//! History, archive bytes, and a named remote ref are inspected before
//! any start file is written. The remote address is read literally.
//! Configuration from the observed repository is not loaded for that read.
//! A named destination is then updated from the admitted id when the
//! candidate contains that commit.

use std::io::{BufRead, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use std::fs;

use flate2::read::GzDecoder;

use super::Binding;

pub(super) fn match_git(repo: &Path, binding: &Binding) -> Result<(), &'static str> {
    if rev(repo, "HEAD")? != binding.candidate {
        return Err("changed-head");
    }
    if rev(repo, "HEAD^1")? != binding.base {
        return Err("changed-base");
    }
    if rev(repo, &binding.destination)? != binding.candidate {
        return Err("changed-destination");
    }
    Ok(())
}

pub(super) fn match_remote(root: &Path, binding: &Binding) -> Result<(), &'static str> {
    let (Some(remote), Some(expect)) = (&binding.remote, &binding.expect) else {
        if binding.remote.is_some() || binding.expect.is_some() {
            return Err("missing-binding");
        }
        return Ok(());
    };
    if !super::remote_ok(remote) {
        return Err("missing-binding");
    }
    let git_dir = fresh_git_dir(root)?;
    let output = literal_git(root, &git_dir)
        .ok_or("unchecked-disclosure")?
        .args([
            "ls-remote",
            "--end-of-options",
            remote.as_str(),
            binding.destination.as_str(),
        ])
        .stderr(Stdio::null())
        .output();
    let _ = clear_scratch(root, &git_dir);
    let output = output.map_err(|_| "unchecked-disclosure")?;
    if !output.status.success() {
        return Err("unchecked-disclosure");
    }
    let text = String::from_utf8(output.stdout).map_err(|_| "unchecked-disclosure")?;
    let mut lines = text.lines().filter(|line| !line.is_empty());
    let Some(line) = lines.next() else {
        return Err("changed-destination");
    };
    if lines.next().is_some() {
        return Err("unchecked-disclosure");
    }
    let Some((oid, name)) = line.trim_end_matches('\r').split_once('\t') else {
        return Err("unchecked-disclosure");
    };
    if !super::is_hex(oid, 40)
        || oid.to_ascii_lowercase() != expect.as_str()
        || name != binding.destination
    {
        return Err("changed-destination");
    }
    Ok(())
}

/// Moves the destination from the admitted id to the candidate.
///
/// The candidate must contain the admitted commit. The ref command
/// receives that admitted id. This function does not read the destination
/// again. A completed move returns `Ok(true)`. A binding without a remote
/// returns `Ok(false)`.
pub(super) fn update_remote(binding: &Binding) -> Result<bool, &'static str> {
    let (Some(remote), Some(expect)) = (&binding.remote, &binding.expect) else {
        return Ok(false);
    };
    if !super::remote_ok(remote) || !super::ref_ok(&binding.destination) {
        return Err("missing-binding");
    }
    let path = Path::new(remote);
    let meta = fs::symlink_metadata(path).map_err(|_| "unchecked-disclosure")?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("unchecked-disclosure");
    }
    let ancestor = git(path)
        .ok_or("unchecked-disclosure")?
        .args([
            "merge-base",
            "--is-ancestor",
            expect.as_str(),
            binding.candidate.as_str(),
        ])
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "unchecked-disclosure")?;
    if !ancestor.success() {
        return Err("changed-destination");
    }
    let status = git(path)
        .ok_or("unchecked-disclosure")?
        .args([
            "update-ref",
            "--no-deref",
            binding.destination.as_str(),
            binding.candidate.as_str(),
            expect.as_str(),
        ])
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "unchecked-disclosure")?;
    if status.success() {
        Ok(true)
    } else {
        Err("changed-destination")
    }
}

pub(super) fn history_clear(repo: &Path, binding: &Binding) -> Result<(), &'static str> {
    let ids = object_ids(repo)?;
    let mut child = batch(repo)?;
    let mut stdin = child.stdin.take().ok_or("unchecked-disclosure")?;
    let stdout = child.stdout.take().ok_or("unchecked-disclosure")?;
    let writer = std::thread::spawn(move || {
        for id in ids {
            if writeln!(stdin, "{id}").is_err() {
                break;
            }
        }
    });
    let scanned = scan_reader(std::io::BufReader::new(stdout), binding);
    let _ = writer.join();
    let status = child.wait().map_err(|_| "unchecked-disclosure")?;
    match scanned {
        Err(reason) => Err(reason),
        Ok(()) if status.success() => Ok(()),
        Ok(()) => Err("unchecked-disclosure"),
    }
}

pub(super) fn package_clear(package: &[u8], binding: &Binding) -> Result<(), &'static str> {
    if binding.exposed("", package) {
        return Err("forbidden-package");
    }
    if package.len() >= 2 && package[0] == 0x1f && package[1] == 0x8b {
        let inflated = inflate(package)?;
        if binding.exposed("", &inflated) {
            return Err("forbidden-package");
        }
    }
    Ok(())
}

fn object_ids(repo: &Path) -> Result<Vec<String>, &'static str> {
    let output = git(repo)
        .ok_or("unchecked-disclosure")?
        .args(["rev-list", "--objects", "HEAD"])
        .output()
        .map_err(|_| "unchecked-disclosure")?;
    if !output.status.success() {
        return Err("unchecked-disclosure");
    }
    let text = String::from_utf8(output.stdout).map_err(|_| "unchecked-disclosure")?;
    let mut ids = Vec::new();
    for line in text.lines() {
        let Some(id) = line.split_whitespace().next() else {
            continue;
        };
        if super::is_hex(id, 40) && !ids.iter().any(|seen| seen == id) {
            ids.push(id.to_owned());
        }
    }
    if ids.is_empty() {
        Err("unchecked-disclosure")
    } else {
        Ok(ids)
    }
}

fn batch(repo: &Path) -> Result<std::process::Child, &'static str> {
    git(repo)
        .ok_or("unchecked-disclosure")?
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "unchecked-disclosure")
}

fn scan_reader(mut reader: impl BufRead, binding: &Binding) -> Result<(), &'static str> {
    let mut seen = 0usize;
    loop {
        let mut header = Vec::new();
        let read = reader
            .read_until(b'\n', &mut header)
            .map_err(|_| "unchecked-disclosure")?;
        if read == 0 {
            break;
        }
        if header.last() != Some(&b'\n') {
            return Err("unchecked-disclosure");
        }
        header.pop();
        let header = std::str::from_utf8(&header).map_err(|_| "unchecked-disclosure")?;
        if header.ends_with(" missing") {
            return Err("unchecked-disclosure");
        }
        let mut parts = header.split(' ');
        let oid = parts.next().ok_or("unchecked-disclosure")?;
        let _kind = parts.next().ok_or("unchecked-disclosure")?;
        let size: usize = parts
            .next()
            .ok_or("unchecked-disclosure")?
            .parse()
            .map_err(|_| "unchecked-disclosure")?;
        if parts.next().is_some() || !super::is_hex(oid, 40) {
            return Err("unchecked-disclosure");
        }
        if size > super::OBJECT_LIMIT {
            return Err("unchecked-disclosure");
        }
        let mut body = vec![0u8; size];
        reader
            .read_exact(&mut body)
            .map_err(|_| "unchecked-disclosure")?;
        let mut newline = [0u8; 1];
        reader
            .read_exact(&mut newline)
            .map_err(|_| "unchecked-disclosure")?;
        if newline[0] != b'\n' {
            return Err("unchecked-disclosure");
        }
        if binding.exposed(oid, &body) {
            return Err("forbidden-history");
        }
        seen += 1;
    }
    if seen == 0 {
        Err("unchecked-disclosure")
    } else {
        Ok(())
    }
}

fn inflate(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut decoder = GzDecoder::new(bytes);
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let read = decoder.read(&mut buf).map_err(|_| "unchecked-disclosure")?;
        if read == 0 {
            break;
        }
        if out.len().saturating_add(read) > super::OBJECT_LIMIT {
            return Err("unchecked-disclosure");
        }
        out.extend_from_slice(&buf[..read]);
    }
    Ok(out)
}

fn rev(repo: &Path, spec: &str) -> Result<String, &'static str> {
    let output = git(repo)
        .ok_or("unchecked-disclosure")?
        .args(["rev-parse", "--verify", "--end-of-options", spec])
        .output()
        .map_err(|_| "unchecked-disclosure")?;
    if !output.status.success() {
        return Err("unchecked-disclosure");
    }
    let text = String::from_utf8(output.stdout).map_err(|_| "unchecked-disclosure")?;
    let text = text.trim_end_matches(['\n', '\r']);
    if super::is_hex(text, 40) {
        Ok(text.to_ascii_lowercase())
    } else {
        Err("unchecked-disclosure")
    }
}

fn fresh_git_dir(root: &Path) -> Result<std::path::PathBuf, &'static str> {
    let scratch = root.join("remote-view.git");
    clear_scratch(root, &scratch)?;
    fs::create_dir(&scratch).map_err(|_| "unchecked-disclosure")?;
    fs::create_dir(scratch.join("objects")).map_err(|_| "unchecked-disclosure")?;
    fs::create_dir(scratch.join("refs")).map_err(|_| "unchecked-disclosure")?;
    fs::write(scratch.join("HEAD"), b"ref: refs/heads/trunk\n")
        .map_err(|_| "unchecked-disclosure")?;
    fs::write(
        scratch.join("config"),
        b"[core]\n\trepositoryformatversion = 0\n\tbare = true\n",
    )
    .map_err(|_| "unchecked-disclosure")?;
    Ok(scratch)
}

fn clear_scratch(root: &Path, scratch: &Path) -> Result<(), &'static str> {
    match fs::symlink_metadata(scratch) {
        Ok(meta) => {
            if !meta.is_dir() || meta.file_type().is_symlink() {
                return Err("unchecked-disclosure");
            }
            let canonical = fs::canonicalize(scratch).map_err(|_| "unchecked-disclosure")?;
            if !canonical.starts_with(root)
                || canonical.file_name().and_then(|name| name.to_str()) != Some("remote-view.git")
            {
                return Err("unchecked-disclosure");
            }
            fs::remove_dir_all(canonical).map_err(|_| "unchecked-disclosure")?;
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err("unchecked-disclosure"),
    }
    Ok(())
}

fn literal_git(root: &Path, git_dir: &Path) -> Option<Command> {
    let path = std::env::var_os("PATH")?;
    let ceiling = root.to_str()?;
    let git_dir = git_dir.to_str()?;
    if ceiling.contains(['\n', '\r']) || git_dir.contains(['\n', '\r']) {
        return None;
    }
    let mut command = Command::new("git");
    command
        .env_clear()
        .env("PATH", path)
        .env("HOME", root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_DIR", git_dir)
        .env("GIT_CEILING_DIRECTORIES", ceiling)
        .current_dir(root);
    Some(command)
}

fn git(repo: &Path) -> Option<Command> {
    let path = std::env::var_os("PATH")?;
    let directory = repo.to_str()?;
    if directory.contains('\n') {
        return None;
    }
    let mut command = Command::new("git");
    command
        .env_clear()
        .env("PATH", path)
        .env("HOME", repo)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("-c")
        .arg(format!("safe.directory={directory}"))
        .arg("-C")
        .arg(repo);
    Some(command)
}
