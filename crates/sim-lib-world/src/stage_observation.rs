// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stage execution record a later process can check.
//!
//! `ExecutionBond::issue` writes the counter and the body under
//! `stage-observations` in the native directory. The file name is the
//! counter-mac. A fresh process recomputes that mac. A copied digest,
//! a missing directory, and a body from another execution do not match.

use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rustix::fs::{
    AtFlags, FileType, FlockOperation, Mode, OFlags, fchmod, flock, fstat, fsync, mkdirat, open,
    openat, renameat, statat, unlinkat,
};
use rustix::io::Errno;

const LIMIT: u64 = 4096;

thread_local! {
    static ROOT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static NESTED_PUBLICATION: Cell<u32> = const { Cell::new(0) };
}

/// Holds the owner's succession record across one stage execution.
///
/// A proof specimen calls `succeed` while that execution is still on the
/// stack. The specimen's record is its return value. It must not replace
/// the bytes this owner already published.
pub(crate) struct PublicationHold;

impl PublicationHold {
    pub(crate) fn enter() -> Self {
        NESTED_PUBLICATION.with(|slot| slot.set(slot.get().saturating_add(1)));
        Self
    }
}

impl Drop for PublicationHold {
    fn drop(&mut self) {
        NESTED_PUBLICATION.with(|slot| slot.set(slot.get().saturating_sub(1)));
    }
}

pub(crate) fn publication_is_nested() -> bool {
    NESTED_PUBLICATION.with(|slot| slot.get() > 0)
}

#[cfg(test)]
pub(super) fn set_root(path: Option<PathBuf>) {
    ROOT.with(|slot| *slot.borrow_mut() = path);
}

pub(super) fn persist(counter: u64, body: &str, mac: &[u8; 32]) -> bool {
    let Some(root) = root_path() else {
        return true;
    };
    if body.bytes().any(|byte| byte == b'\n' || byte == b'\r') {
        return false;
    }
    write_record(&root, counter, body, mac)
}

pub(super) fn matches_recorded(mac: &[u8; 32], body: &str) -> bool {
    let Some(root) = root_path() else {
        return false;
    };
    read_match(&root, mac, body)
}

fn root_path() -> Option<PathBuf> {
    let local = ROOT.with(|slot| slot.borrow().clone());
    if local.is_some() {
        return local;
    }
    let value = std::env::var_os("SIM_WORLD_NATIVE_DIR")?;
    (!value.is_empty()).then(|| PathBuf::from(value))
}

pub(super) fn observation_root() -> Option<PathBuf> {
    root_path()
}

fn write_record(root: &Path, counter: u64, body: &str, mac: &[u8; 32]) -> bool {
    if !crate::converge::native_store::ensure_private_root(root) {
        return false;
    }
    let Some(parent) = open_private_dir(root) else {
        return false;
    };
    let Some(dir) = ensure_observations(&parent) else {
        return false;
    };
    let Some(_lock) = observation_lock(&dir) else {
        return false;
    };
    let name = super::encode_mac(*mac);
    let payload = format!("v1\n{counter}\n{body}");
    write_atomic(&dir, &name, payload.as_bytes())
}

fn read_match(root: &Path, mac: &[u8; 32], body: &str) -> bool {
    let Some(parent) = open_private_dir(root) else {
        return false;
    };
    let Some(dir) = open_observations(&parent) else {
        return false;
    };
    let name = super::encode_mac(*mac);
    let Some(bytes) = read_private(&dir, &name) else {
        return false;
    };
    let Some((counter, stored)) = parse_record(&bytes) else {
        return false;
    };
    stored == body && super::mac_for(counter, &stored) == *mac
}

/// Outcome of one attempt to store a cleanup commitment.
pub(crate) enum CleanupCommit {
    /// This call wrote the commitment after the measurement closure.
    Stored,
    /// A commitment for this occurrence was already present. The measurement
    /// closure was not called.
    Kept,
    /// The commitment was not written.
    Refused,
}

/// Publish the producer's measurement and its independent owner commitment
/// under the same writer lock. A lost acknowledgement leaves readers able
/// to compare the two durable values, or refuse a partial update. An
/// existing commitment for this occurrence stays in place, and the
/// measurement closure is not called.
pub(crate) fn record_cleanup(
    root: &Path,
    occurrence: &str,
    digest: &[u8; 32],
    publish: impl FnOnce() -> bool,
) -> CleanupCommit {
    let Some(parent) = open_private_dir(root) else {
        return CleanupCommit::Refused;
    };
    let Some(dir) = ensure_observations(&parent) else {
        return CleanupCommit::Refused;
    };
    let Some(_lock) = observation_lock(&dir) else {
        return CleanupCommit::Refused;
    };
    let name = format!("cleanup-{occurrence}");
    if read_private(&dir, &name).is_some() {
        return CleanupCommit::Kept;
    }
    if publish() && write_atomic(&dir, &name, digest) && fsync(&parent).is_ok() {
        CleanupCommit::Stored
    } else {
        CleanupCommit::Refused
    }
}

pub(crate) fn cleanup_matches(root: &Path, occurrence: &str, digest: &[u8; 32]) -> bool {
    let Some(parent) = open_private_dir(root) else {
        return false;
    };
    let Some(dir) = open_observations(&parent) else {
        return false;
    };
    read_private(&dir, &format!("cleanup-{occurrence}")).as_deref() == Some(digest.as_slice())
}

fn open_private_dir(path: &Path) -> Option<File> {
    let fd = open(
        path,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    let file = File::from(fd);
    private_dir(&file).then_some(file)
}

fn ensure_observations(parent: &File) -> Option<File> {
    match statat(parent, "stage-observations", AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) if private_dir_stat(&stat) => open_subdir(parent),
        Ok(_) => None,
        Err(Errno::NOENT) => create_observations(parent),
        Err(_) => None,
    }
}

fn create_observations(parent: &File) -> Option<File> {
    if let Err(error) = mkdirat(parent, "stage-observations", Mode::from_raw_mode(0o700)) {
        if error == Errno::EXIST {
            return open_subdir(parent);
        }
        return None;
    }
    let file = open_subdir(parent)?;
    fchmod(&file, Mode::from_raw_mode(0o700)).ok()?;
    private_dir(&file).then_some(file)
}

fn open_observations(parent: &File) -> Option<File> {
    let file = open_subdir(parent)?;
    private_dir(&file).then_some(file)
}

fn open_subdir(parent: &File) -> Option<File> {
    let fd = openat(
        parent,
        "stage-observations",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .ok()?;
    Some(File::from(fd))
}

fn observation_lock(dir: &File) -> Option<File> {
    let fd = match openat(
        dir,
        ".lock",
        OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => openat(
            dir,
            ".lock",
            OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        )
        .ok()?,
        Err(_) => return None,
    };
    let file = File::from(fd);
    fchmod(&file, Mode::from_raw_mode(0o600)).ok()?;
    flock(&file, FlockOperation::LockExclusive).ok()?;
    let stat = fstat(&file).ok()?;
    private_file(&stat).then_some(file)
}

fn write_atomic(dir: &File, name: &str, bytes: &[u8]) -> bool {
    replace_synced(dir, name, bytes, |dir| fsync(dir).is_ok())
}

fn replace_synced(
    dir: &File,
    name: &str,
    bytes: &[u8],
    confirm_directory: impl FnOnce(&File) -> bool,
) -> bool {
    let temp = format!(
        ".n.{}.{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    );
    let Ok(fd) = openat(
        dir,
        temp.as_str(),
        OFlags::RDWR | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    ) else {
        return false;
    };
    let mut file = File::from(fd);
    if fchmod(&file, Mode::from_raw_mode(0o600)).is_err()
        || file.write_all(bytes).is_err()
        || fsync(&file).is_err()
    {
        let _ = unlinkat(dir, temp.as_str(), AtFlags::empty());
        return false;
    }
    let Ok(stat) = fstat(&file) else {
        let _ = unlinkat(dir, temp.as_str(), AtFlags::empty());
        return false;
    };
    if !private_file(&stat) || renameat(dir, temp.as_str(), dir, name).is_err() {
        let _ = unlinkat(dir, temp.as_str(), AtFlags::empty());
        return false;
    }
    // Rename already replaced the prior name. Losing the acknowledgement
    // leaves that effect uncertain. A later reader syncs its own observation.
    confirm_directory(dir)
}

fn read_private(dir: &File, name: &str) -> Option<Vec<u8>> {
    read_named(dir, name, LIMIT)
}

const SUCCESSION_FILE: &str = "succession-record";
pub(super) const SUCCESSION_LIMIT: u64 = 65_536;

#[path = "succession_log.rs"]
mod succession_log;
pub(crate) use succession_log::note_selected;
pub(super) use succession_log::{
    begin_succession, is_open, note_if_open, note_records_if_open, note_with_log,
    publish_succession,
};

thread_local! {
    static SUCCESSION: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(super) fn read_succession() -> Option<String> {
    match read_succession_state() {
        SuccessionRead::Present(text) => Some(text),
        SuccessionRead::Absent | SuccessionRead::Unreadable => None,
    }
}

/// A succession file, distinguished from a missing one.
pub(crate) enum SuccessionRead {
    /// No observation root holds a record, or the record file is absent.
    Absent,
    /// A root is set and the record cannot be read as a private text file.
    Unreadable,
    /// The private record text.
    Present(String),
}

/// Reads the succession record without treating a failed read as absence.
pub(crate) fn read_succession_state() -> SuccessionRead {
    let Some(root) = root_path() else {
        return match SUCCESSION.with(|slot| slot.borrow().clone()) {
            Some(text) => SuccessionRead::Present(text),
            None => SuccessionRead::Absent,
        };
    };
    let Some(dir) = open_private_dir(&root) else {
        return SuccessionRead::Unreadable;
    };
    match read_named_state(&dir, SUCCESSION_FILE, SUCCESSION_LIMIT) {
        Named::Absent => SuccessionRead::Absent,
        Named::Unreadable => SuccessionRead::Unreadable,
        Named::Present(bytes) => match String::from_utf8(bytes) {
            Ok(text) => SuccessionRead::Present(text),
            Err(_) => SuccessionRead::Unreadable,
        },
    }
}

enum Named {
    Absent,
    Unreadable,
    Present(Vec<u8>),
}

fn read_named(dir: &File, name: &str, limit: u64) -> Option<Vec<u8>> {
    match read_named_state(dir, name, limit) {
        Named::Present(bytes) => Some(bytes),
        Named::Absent | Named::Unreadable => None,
    }
}

fn read_named_state(dir: &File, name: &str, limit: u64) -> Named {
    let fd = match openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Named::Absent,
        Err(_) => return Named::Unreadable,
    };
    let mut file = File::from(fd);
    let Ok(stat) = fstat(&file) else {
        return Named::Unreadable;
    };
    if !private_file(&stat) || stat.st_size < 0 || stat.st_size as u64 > limit {
        return Named::Unreadable;
    }
    let mut bytes = vec![0_u8; stat.st_size as usize];
    if file.read_exact(&mut bytes).is_err() || fsync(dir).is_err() {
        return Named::Unreadable;
    }
    Named::Present(bytes)
}

pub(super) fn recorded_stage_one(occurrence: &str) -> bool {
    if occurrence.is_empty() || occurrence.contains('|') || occurrence.contains('\n') {
        return false;
    }
    let prefix = format!("stage-one|{occurrence}|");
    recorded_pairs()
        .into_iter()
        .any(|(_, body)| body.starts_with(&prefix))
}

/// Mac and body of each bond file whose mac still covers that body.
pub(super) fn recorded_pairs() -> Vec<(String, String)> {
    let Some(root) = root_path() else {
        return Vec::new();
    };
    let Some(parent) = open_private_dir(&root) else {
        return Vec::new();
    };
    let Some(dir) = open_observations(&parent) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(root.join("stage-observations")) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if name.len() != 64 || !name.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        let Some(bytes) = read_private(&dir, &name) else {
            continue;
        };
        let Some((counter, body)) = parse_record(&bytes) else {
            continue;
        };
        if super::encode_mac(super::mac_for(counter, &body)) == name {
            found.push((name, body));
        }
    }
    found
}

fn parse_record(bytes: &[u8]) -> Option<(u64, String)> {
    if bytes.iter().filter(|byte| **byte == b'\n').count() != 2 {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.split('\n');
    if lines.next() != Some("v1") {
        return None;
    }
    let counter_text = lines.next()?;
    let body = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    let counter = counter_text.parse::<u64>().ok()?;
    if counter.to_string() != counter_text {
        return None;
    }
    Some((counter, body.to_owned()))
}

fn private_dir(file: &File) -> bool {
    fstat(file).ok().is_some_and(|stat| private_dir_stat(&stat))
}

fn private_dir_stat(stat: &rustix::fs::Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode).is_dir() && mode_bits(stat.st_mode) == 0o700
}

fn private_file(stat: &rustix::fs::Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode).is_file()
        && mode_bits(stat.st_mode) == 0o600
        && stat.st_nlink == 1
}

fn mode_bits(mode: rustix::fs::RawMode) -> u32 {
    Mode::from_raw_mode(mode).bits() & 0o777
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};

    use super::super::ExecutionBond;

    const BODY: &str = "stage-one|world-final|subject|40|aa|bb|10000|9500|7000|true";

    #[test]
    fn a_lost_directory_acknowledgement_preserves_the_installed_log_for_recovery() {
        let root = crate::converge::native_store::private_hold_dir();
        let dir = super::open_private_dir(&root).expect("private root");
        let name = super::SUCCESSION_FILE;
        assert!(super::write_atomic(&dir, name, b"prior"));
        assert!(!super::replace_synced(
            &dir,
            name,
            b"prior and append",
            |_| false
        ));
        drop(dir);
        let reopened = super::open_private_dir(&root).expect("reopen");
        assert_eq!(
            super::read_named(&reopened, name, 32).as_deref(),
            Some(b"prior and append".as_slice())
        );
        std::fs::remove_dir_all(root).expect("retire");
    }

    #[test]
    fn a_fresh_process_matches_a_recorded_body() {
        if std::env::var_os("SIM_WORLD_BOND_CHILD").is_some() {
            child_match();
            return;
        }
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        super::set_root(Some(root.clone()));
        let bond = ExecutionBond::issue(BODY);
        super::set_root(None);
        assert!(bond.matches(BODY), "issuer rejected its own body");
        assert!(
            !bond.matches("stage-one|other-occurrence|subject|40|aa|bb|10000|9500|7000|true"),
            "issuer accepted another occurrence"
        );
        let pure = ExecutionBond::digest_hex(BODY);
        let copied = ExecutionBond::decode(&pure).expect("pure hex");
        plant(&root, &pure, BODY);
        assert!(!copied.matches(BODY), "issuer accepted a copied digest");
        assert!(!ExecutionBond::invalid().matches(BODY));
        let blocked = root.join("not-a-directory");
        std::fs::write(&blocked, b"x").expect("block file");
        super::set_root(Some(blocked));
        let rejected = ExecutionBond::issue("stage-one|blocked");
        super::set_root(None);
        assert!(
            !rejected.matches("stage-one|blocked"),
            "a failed record became a matching bond"
        );
        let matched = spawn(&root, &bond.encode(), "match");
        assert!(matched.contains("BOND_MATCH match"), "{matched}");
        let missed = spawn_without_dir(&bond.encode());
        assert!(missed.contains("BOND_MATCH miss"), "{missed}");
        let _ = std::fs::remove_dir_all(&root);
    }

    fn child_match() {
        let hex = std::env::var("SIM_WORLD_BOND_HEX").expect("hex");
        let pure = std::env::var("SIM_WORLD_BOND_PURE").expect("pure");
        let bond = ExecutionBond::decode(&hex).expect("bond hex");
        let copied = ExecutionBond::decode(&pure).expect("pure hex");
        let expect = std::env::var("SIM_WORLD_BOND_EXPECT").expect("expect");
        if expect == "miss" {
            assert!(
                !bond.matches(BODY),
                "a process without the record matched it"
            );
            println!("BOND_MATCH miss");
            return;
        }
        assert!(
            bond.matches(BODY),
            "fresh process rejected the recorded body"
        );
        assert!(
            !bond.matches("stage-one|other-occurrence|subject|40|aa|bb|10000|9500|7000|true"),
            "fresh process accepted another occurrence"
        );
        assert!(
            !copied.matches(BODY),
            "fresh process accepted a copied digest"
        );
        println!("BOND_MATCH match");
    }

    fn plant(root: &std::path::Path, name: &str, body: &str) {
        let path = root.join("stage-observations").join(name);
        std::fs::write(&path, format!("v1\n1\n{body}")).expect("plant");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .expect("plant mode");
    }

    fn spawn(root: &std::path::Path, hex: &str, expect: &str) -> String {
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "a_fresh_process_matches_a_recorded_body",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("SIM_WORLD_BOND_CHILD", "1")
            .env("SIM_WORLD_BOND_EXPECT", expect)
            .env("SIM_WORLD_BOND_HEX", hex)
            .env("SIM_WORLD_BOND_PURE", ExecutionBond::digest_hex(BODY))
            .env("SIM_WORLD_NATIVE_DIR", root)
            .stdin(Stdio::null())
            .output()
            .expect("fresh process");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            output.status.success(),
            "fresh process failed\n{stdout}\n{stderr}"
        );
        stdout
    }

    fn spawn_without_dir(hex: &str) -> String {
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "a_fresh_process_matches_a_recorded_body",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("SIM_WORLD_BOND_CHILD", "1")
            .env("SIM_WORLD_BOND_EXPECT", "miss")
            .env("SIM_WORLD_BOND_HEX", hex)
            .env("SIM_WORLD_BOND_PURE", ExecutionBond::digest_hex(BODY))
            .env_remove("SIM_WORLD_NATIVE_DIR")
            .stdin(Stdio::null())
            .output()
            .expect("fresh process");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            output.status.success(),
            "fresh process failed\n{stdout}\n{stderr}"
        );
        stdout
    }

    struct ClearRoot;

    impl Drop for ClearRoot {
        fn drop(&mut self) {
            super::set_root(None);
        }
    }
}
