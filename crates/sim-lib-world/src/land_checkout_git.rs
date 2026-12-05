// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reads the committed blob without the checkout's git configuration.
//!
//! Git runs against a private bare directory in the caller's home. That
//! directory names the checkout's object store and carries no includes,
//! aliases, or hooks. A config file beside the checkout is not opened.
//! The process temporary directory is not used: it may be another user's
//! scratch, and this directory holds only the short-lived git metadata.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use rustix::fs::{FileType, Mode, OFlags, fstat, open};

const HEAD_LIMIT: u64 = 4096;
const PACKED_LIMIT: u64 = 1_048_576;
const HOPS: usize = 8;

pub(super) fn committed(root: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let git_dir = real_git_dir(root)?;
    let sha = resolve_head(&git_dir)?;
    match args {
        ["rev-parse", "HEAD"] => Some(format!("{sha}\n").into_bytes()),
        ["show", "HEAD:src/a.txt"] => show_blob(&git_dir, &sha),
        _ => None,
    }
}

fn real_git_dir(root: &Path) -> Option<PathBuf> {
    let path = root.join(".git");
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return None;
    }
    Some(path)
}

fn resolve_head(git_dir: &Path) -> Option<String> {
    let mut current = "HEAD".to_string();
    for _ in 0..HOPS {
        match loose(git_dir, &current)? {
            Loose::Unsafe => return None,
            Loose::Missing => {
                if current == "HEAD" {
                    return None;
                }
                return packed(git_dir, &current);
            }
            Loose::Bytes(bytes) => {
                let text = String::from_utf8(bytes).ok()?;
                let text = text.trim();
                if is_sha(text) {
                    return Some(text.to_string());
                }
                let rest = text.strip_prefix("ref: ")?.trim();
                if rest.is_empty() {
                    return None;
                }
                current = rest.to_string();
            }
        }
    }
    None
}

enum Loose {
    Missing,
    Unsafe,
    Bytes(Vec<u8>),
}

fn loose(git_dir: &Path, name: &str) -> Option<Loose> {
    if name.is_empty() || name.bytes().any(|byte| byte == 0 || byte == b'\\') {
        return Some(Loose::Unsafe);
    }
    let mut acc = git_dir.to_path_buf();
    let parts: Vec<&str> = name.split('/').collect();
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty() || *part == "." || *part == ".." {
            return Some(Loose::Unsafe);
        }
        acc.push(part);
        let last = index + 1 == parts.len();
        match fs::symlink_metadata(&acc) {
            Ok(meta) if meta.file_type().is_symlink() => return Some(Loose::Unsafe),
            Ok(meta) if last && meta.is_file() => {
                return read_nofollow(&acc, HEAD_LIMIT).map(Loose::Bytes);
            }
            Ok(_) if last => return Some(Loose::Unsafe),
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Some(Loose::Unsafe),
            Err(err) if last && err.kind() == std::io::ErrorKind::NotFound => {
                return Some(Loose::Missing);
            }
            Err(_) => return Some(Loose::Unsafe),
        }
    }
    Some(Loose::Unsafe)
}

fn packed(git_dir: &Path, name: &str) -> Option<String> {
    let path = git_dir.join("packed-refs");
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return None;
    }
    let bytes = read_nofollow(&path, PACKED_LIMIT)?;
    let text = String::from_utf8(bytes).ok()?;
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') || line.starts_with('^') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(sha) = parts.next() else {
            continue;
        };
        let Some(found) = parts.next() else {
            continue;
        };
        if parts.next().is_some() {
            continue;
        }
        if found == name && is_sha(sha) {
            return Some(sha.to_string());
        }
    }
    None
}

fn show_blob(git_dir: &Path, sha: &str) -> Option<Vec<u8>> {
    let objects = objects_path(git_dir)?;
    let scratch = Scratch::new()?;
    scratch.write_repo(sha, &objects)?;
    let path = std::env::var_os("PATH")?;
    let output = Command::new("git")
        .env_clear()
        .env("PATH", path)
        .env("HOME", &scratch.path)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_NO_LAZY_FETCH", "1")
        .current_dir(&scratch.path)
        .arg("--git-dir")
        .arg(&scratch.git)
        .args(["cat-file", "blob", &format!("{sha}:src/a.txt")])
        .output()
        .ok()?;
    if output.status.success() {
        Some(output.stdout)
    } else {
        None
    }
}

fn objects_path(git_dir: &Path) -> Option<PathBuf> {
    let fd = open(
        git_dir.join("objects"),
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let stat = fstat(&fd).ok()?;
    if !FileType::from_raw_mode(stat.st_mode).is_dir() {
        return None;
    }
    let me = fs::metadata("/proc/self").ok()?.uid();
    if stat.st_uid != me {
        return None;
    }
    let link = fs::read_link(format!("/proc/self/fd/{}", fd.as_raw_fd())).ok()?;
    if !link.is_absolute() || link.as_os_str().as_bytes().contains(&b'\n') {
        return None;
    }
    Some(link)
}

fn read_nofollow(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let stat = fstat(&fd).ok()?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() || stat.st_size < 0 {
        return None;
    }
    if stat.st_size as u64 > limit {
        return None;
    }
    let mut file = File::from(fd);
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > limit {
        None
    } else {
        Some(bytes)
    }
}

fn is_sha(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

struct Scratch {
    path: PathBuf,
    git: PathBuf,
}

impl Scratch {
    fn new() -> Option<Self> {
        let name = format!(".sim-land-git-{}-{}", std::process::id(), nonce()?);
        let path = scratch_parent()?.join(name);
        DirBuilder::new().mode(0o700).create(&path).ok()?;
        let git = path.join("git");
        Some(Self { path, git })
    }

    fn write_repo(&self, sha: &str, objects: &Path) -> Option<()> {
        mkdir(&self.git)?;
        mkdir(&self.git.join("refs"))?;
        mkdir(&self.git.join("objects"))?;
        mkdir(&self.git.join("objects/info"))?;
        write_new(&self.git.join("HEAD"), format!("{sha}\n").as_bytes())?;
        write_new(
            &self.git.join("config"),
            b"[core]\n\trepositoryformatversion = 0\n\tbare = true\n",
        )?;
        let mut line = objects.as_os_str().as_bytes().to_vec();
        line.push(b'\n');
        write_new(&self.git.join("objects/info/alternates"), &line)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn mkdir(path: &Path) -> Option<()> {
    DirBuilder::new().mode(0o700).create(path).ok()
}

fn write_new(path: &Path, bytes: &[u8]) -> Option<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .ok()?;
    file.write_all(bytes).ok()
}

fn scratch_parent() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if !home.is_absolute() || home.as_os_str().as_bytes().contains(&b'\n') {
        return None;
    }
    let meta = fs::symlink_metadata(&home).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return None;
    }
    let me = fs::metadata("/proc/self").ok()?.uid();
    if meta.uid() != me || meta.mode() & 0o200 == 0 {
        return None;
    }
    Some(home)
}

fn nonce() -> Option<String> {
    let mut bytes = [0_u8; 8];
    File::open("/dev/urandom")
        .ok()?
        .read_exact(&mut bytes)
        .ok()?;
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        hex.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        hex.push(char::from(b"0123456789abcdef"[(byte & 0x0f) as usize]));
    }
    Some(hex)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    use super::committed;

    #[test]
    fn an_outside_include_is_not_read() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/lc07-git-include");
        let _ = fs::remove_dir_all(&root);
        let repo = root.join("repo");
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::write(repo.join("src/a.txt"), b"a\nb\nc\n").unwrap();
        git(&repo, &["init", "-b", "main"]);
        git(&repo, &["config", "user.email", "bo@idipsum.se"]);
        git(&repo, &["config", "user.name", "Bo Herlin"]);
        git(&repo, &["add", "src/a.txt"]);
        git(&repo, &["commit", "-m", "base"]);
        let outside = root.join("outside");
        fs::create_dir_all(&outside).unwrap();
        let included = outside.join("included");
        fs::write(&included, b"not config [\n").unwrap();
        git(
            &repo,
            &["config", "include.path", &included.display().to_string()],
        );
        let home = PathBuf::from(std::env::var_os("HOME").expect("home"));
        let before = scratch_left(&home);
        let direct = Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["cat-file", "blob", "HEAD:src/a.txt"])
            .output()
            .unwrap();
        assert!(!direct.status.success());
        let bytes = committed(&repo, &["show", "HEAD:src/a.txt"]).expect("blob");
        assert_eq!(bytes, b"a\nb\nc\n");
        let head = committed(&repo, &["rev-parse", "HEAD"]).expect("head");
        let head = String::from_utf8(head).unwrap();
        assert_eq!(head.trim().len(), 40);
        assert_eq!(scratch_left(&home), before);
        let _ = fs::remove_dir_all(&root);
    }

    fn scratch_left(home: &std::path::Path) -> usize {
        fs::read_dir(home)
            .unwrap()
            .filter(|entry| {
                entry.as_ref().ok().is_some_and(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".sim-land-git-")
                })
            })
            .count()
    }

    fn git(root: &std::path::Path, args: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(root)
            .arg("-c")
            .arg("commit.gpgsign=false")
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
