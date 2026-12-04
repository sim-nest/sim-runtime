// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Launches one pure leaf through the Ubuntu catalog worker.
//!
//! The published runner does not call a launcher for a source-deck leaf.
//! This module runs the sealed program and one changed program through the
//! capsule worker. The worker's launcher is `platform/sandbox/ubuntu-bwrap`.
//! The catalog receipt does not record that launch.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use super::eval::{PROOF_ALPHA, evaluate};

const WORKER: &str = "platform/sandbox/ubuntu-bwrap";
const BODY: &str = "stable line";

struct Receipt {
    launcher_id: String,
    sealed_exit: i32,
    sealed_stdout: String,
    changed_exit: i32,
    changed_stdout: String,
}

/// Launches the pure proof-code leaf once in this process and requires that
/// receipt on every later call.
pub(super) fn require_pure_leaf() -> Result<(), String> {
    static SLOT: OnceLock<Result<Receipt, String>> = OnceLock::new();
    static GATE: Mutex<()> = Mutex::new(());
    let _gate = GATE.lock().map_err(|_| "worker launch lock".to_owned())?;
    let receipt = SLOT.get_or_init(launch_pair);
    match receipt {
        Ok(receipt) => accept(receipt),
        Err(error) => Err(error.clone()),
    }
}

fn accept(receipt: &Receipt) -> Result<(), String> {
    if receipt.launcher_id != WORKER {
        return Err(format!("launcher {}", receipt.launcher_id));
    }
    let expected = evaluate(PROOF_ALPHA, &[BODY.to_owned()]);
    let line = expected.lines().next().unwrap_or("");
    if receipt.sealed_exit != 0
        || !receipt.sealed_stdout.contains(&expected)
        || !receipt.sealed_stdout.contains(line)
        || !receipt.sealed_stdout.contains(BODY)
    {
        return Err(format!(
            "sealed exit {} stdout {}",
            receipt.sealed_exit, receipt.sealed_stdout
        ));
    }
    if receipt.changed_exit != 9 || !receipt.changed_stdout.contains("changed program") {
        return Err(format!(
            "changed exit {} stdout {}",
            receipt.changed_exit, receipt.changed_stdout
        ));
    }
    Ok(())
}

fn launch_pair() -> Result<Receipt, String> {
    let proof = existing_file(PathBuf::from(env!("SIM_WORLD_PROOF_BIN")))?;
    let worker = worker_program()?;
    let work = work_dir(proof.parent().ok_or("proof program has no directory")?)?;
    let program = PROOF_ALPHA.to_owned();
    let changed = format!("{program}\nchanged");
    fs::write(work.join("program"), &program).map_err(|error| error.to_string())?;
    fs::write(work.join("changed"), &changed).map_err(|error| error.to_string())?;
    fs::write(work.join("body"), BODY).map_err(|error| error.to_string())?;
    let output = Command::new(&worker)
        .arg(&work)
        .arg(&proof)
        .output()
        .map_err(|error| format!("worker program: {error}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let _ = fs::remove_dir_all(&work);
        return Err(format!("worker status {} {stderr} {stdout}", output.status));
    }
    let receipt = Receipt {
        launcher_id: field(&stdout, "LAUNCHER")?,
        sealed_exit: field(&stdout, "SEALED")?
            .parse()
            .map_err(|error| format!("sealed exit: {error}"))?,
        sealed_stdout: fs::read_to_string(work.join("sealed.out"))
            .map_err(|error| error.to_string())?,
        changed_exit: field(&stdout, "CHANGED")?
            .parse()
            .map_err(|error| format!("changed exit: {error}"))?,
        changed_stdout: fs::read_to_string(work.join("changed.out"))
            .map_err(|error| error.to_string())?,
    };
    let _ = fs::remove_dir_all(&work);
    Ok(receipt)
}

fn field(text: &str, key: &str) -> Result<String, String> {
    let prefix = format!("{key} ");
    text.lines()
        .find_map(|line| line.strip_prefix(&prefix).map(str::to_owned))
        .ok_or_else(|| format!("missing {key}"))
}

fn worker_program() -> Result<PathBuf, String> {
    if let Ok(path) = std::env::var("SIM_UBUNTU_CATALOG_WORKER") {
        return existing_file(PathBuf::from(path));
    }
    let sibling = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../sim-platform-lc00/target/debug/sim-ubuntu-catalog-worker");
    existing_file(sibling)
}

fn existing_file(path: PathBuf) -> Result<PathBuf, String> {
    if path.is_file() {
        Ok(path)
    } else {
        Err(format!("program is not a file: {}", path.display()))
    }
}

fn work_dir(parent: &Path) -> Result<PathBuf, String> {
    let text = parent.to_string_lossy();
    if text.starts_with("/tmp") || text.starts_with("/dev/shm") || text.starts_with("/run/") {
        return Err("proof work is not on a retained disk".to_owned());
    }
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = parent.join(format!(
        "catalog-work-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_pure_leaf_launches_through_the_ubuntu_worker() {
        super::require_pure_leaf().expect("ubuntu worker");
    }
}
