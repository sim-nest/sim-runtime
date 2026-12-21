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
use std::process::{Child, Command, Stdio};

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

/// Outcome of one destination update.
pub(super) enum RemoteWrite {
    /// The binding names no remote, so no ref command runs.
    Skipped,
    /// A confirmed status moved the destination to the candidate.
    Landed,
    /// This call did not move the destination. The reason names why.
    Absent(&'static str),
    /// This call started an update and has no confirmed status.
    Unresolved(&'static str),
}

/// Moves the destination from the admitted id to the candidate.
///
/// The candidate must contain the admitted commit. The ref command
/// receives that admitted id. A confirmed success is one landed update
/// and does not read the destination. Its attempt stays until the start
/// file is recorded. A confirmed refusal leaves the current tip in place
/// and is not a landed update. A lost status, including a signal, keeps
/// the attempt and does not decide from that tip. The child starts only
/// after that attempt is stored and completion still matches it. A
/// failed store does not start the child. A refusal removes only the
/// attempt this caller stored.
pub(super) fn update_remote(root: &Path, binding: &Binding) -> RemoteWrite {
    #[cfg(test)]
    reply_watch::reset();
    let (Some(remote), Some(expect)) = (&binding.remote, &binding.expect) else {
        return RemoteWrite::Skipped;
    };
    if !super::remote_ok(remote) || !super::ref_ok(&binding.destination) {
        return RemoteWrite::Absent("missing-binding");
    }
    let path = Path::new(remote);
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => return RemoteWrite::Absent("unchecked-disclosure"),
    };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return RemoteWrite::Absent("unchecked-disclosure");
    }
    if let Err(reason) = ancestor_status(path, expect, &binding.candidate) {
        return RemoteWrite::Absent(reason);
    }
    match spawn_update(root, path, binding, expect) {
        Spawned::No => RemoteWrite::Absent("unchecked-disclosure"),
        Spawned::Confirmed => RemoteWrite::Landed,
        Spawned::Refused => refused_tip(path, &binding.destination, expect),
        Spawned::Blocked(reason) => RemoteWrite::Absent(reason),
        Spawned::Unknown => {
            // The tip cannot confirm or clear this attempt.
            let _ = destination_id(path, &binding.destination);
            RemoteWrite::Unresolved("unresolved-disclosure")
        }
    }
}

fn ancestor_status(path: &Path, expect: &str, candidate: &str) -> Result<(), &'static str> {
    let status = git(path)
        .ok_or("unchecked-disclosure")?
        .args(["merge-base", "--is-ancestor", expect, candidate])
        .stderr(Stdio::null())
        .status()
        .map_err(|_| "unchecked-disclosure")?;
    if status.success() {
        Ok(())
    } else {
        Err("changed-destination")
    }
}

fn spawn_update(root: &Path, path: &Path, binding: &Binding, expect: &str) -> Spawned {
    let Some(mut command) = git(path) else {
        return Spawned::No;
    };
    command
        .args([
            "update-ref",
            "--no-deref",
            binding.destination.as_str(),
            binding.candidate.as_str(),
            expect,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if !super::attempt::hold(root, &binding.destination, expect, &binding.candidate) {
        return Spawned::No;
    }
    if let Err(reason) = super::owned_before_dispatch(root, binding) {
        release_owned(root, binding, expect);
        return Spawned::Blocked(reason);
    }
    #[cfg(test)]
    let signal = reply_watch::take_signal();
    #[cfg(test)]
    let command = if signal {
        let Some(waiting) = signal_wait(path) else {
            release_owned(root, binding, expect);
            return Spawned::No;
        };
        waiting
    } else {
        command
    };
    let child = match spawn_ref(command) {
        Ok(child) => child,
        Err(()) => {
            release_owned(root, binding, expect);
            return Spawned::No;
        }
    };
    #[cfg(test)]
    let child = signaled(child, signal);
    match classify(child) {
        Reply::Success => Spawned::Confirmed,
        Reply::Refused => {
            release_owned(root, binding, expect);
            Spawned::Refused
        }
        Reply::Unknown => Spawned::Unknown,
    }
}

fn release_owned(root: &Path, binding: &Binding, expect: &str) {
    super::attempt::release_matching(root, &binding.destination, expect, &binding.candidate);
}

/// The ref command exits before a later kill can be its status. This
/// child waits on stdin so `classify` observes the signal.
#[cfg(test)]
fn signal_wait(path: &Path) -> Option<Command> {
    let mut waiting = git(path)?;
    waiting
        .args(["update-ref", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Some(waiting)
}

#[cfg(test)]
fn signaled(mut child: Child, signal: bool) -> Child {
    if signal {
        let _ = child.kill();
    }
    child
}

fn refused_tip(path: &Path, destination: &str, expect: &str) -> RemoteWrite {
    match destination_id(path, destination) {
        Ok(oid) if oid == expect => RemoteWrite::Absent("unchecked-disclosure"),
        Ok(_) => RemoteWrite::Absent("changed-destination"),
        Err(()) => RemoteWrite::Absent("unchecked-disclosure"),
    }
}

enum Spawned {
    No,
    Confirmed,
    Refused,
    Unknown,
    /// This caller stored an attempt and did not dispatch.
    Blocked(&'static str),
}

enum Reply {
    Success,
    Refused,
    Unknown,
}

fn spawn_ref(mut command: Command) -> Result<Child, ()> {
    #[cfg(test)]
    if reply_watch::take_block() {
        return Err(());
    }
    let child = command.spawn().map_err(|_| ())?;
    #[cfg(test)]
    reply_watch::note_spawn();
    Ok(child)
}

fn classify(mut child: Child) -> Reply {
    let waited = child.wait();
    #[cfg(test)]
    if reply_watch::take_lost_status() {
        return Reply::Unknown;
    }
    match waited {
        Ok(status) if status.success() => Reply::Success,
        // A signal has no exit code, so the update's effect is unknown.
        Ok(status) if status.code().is_none() => Reply::Unknown,
        Ok(_) => Reply::Refused,
        Err(_) => Reply::Unknown,
    }
}

fn destination_id(path: &Path, name: &str) -> Result<String, ()> {
    #[cfg(test)]
    if reply_watch::prepare_read() {
        return Err(());
    }
    rev(path, name).map_err(|_| ())
}

pub(super) fn history_clear(repo: &Path, binding: &Binding) -> Result<(), &'static str> {
    scan_history(repo, binding, false)
}

/// Scans history while the caller holds this attempt.
///
/// The scan starts after admission has been read. A caller compares
/// that admission again after this function returns.
pub(super) fn history_while_held(repo: &Path, binding: &Binding) -> Result<(), &'static str> {
    scan_history(repo, binding, true)
}

fn scan_history(repo: &Path, binding: &Binding, during_hold: bool) -> Result<(), &'static str> {
    let ids = object_ids(repo)?;
    if during_hold {
        super::fire_during_history();
    }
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

#[cfg(test)]
#[path = "promote_disclosure_reply_watch.rs"]
mod reply_watch;

#[cfg(test)]
pub(super) use reply_watch::{
    arm_after_lost, arm_block_spawn, arm_hide_destination, arm_lose_exit, arm_lose_wait,
    arm_signal_child, clear_lost_reply, destination_was_read, update_spawns,
};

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
