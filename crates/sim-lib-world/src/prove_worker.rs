// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Sends one catalog leaf to the Ubuntu worker and reads that leaf's receipt.
//!
//! Each required proof uses its own program and its own projected texts.
//! The worker identity is `platform/sandbox/ubuntu-bwrap`. Conclusion 23
//! also sends one changed program and requires that receipt to fail.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;

use super::eval::{code_for, evaluate, frame_texts, split_text_lists};

const WORKER: &str = "platform/sandbox/ubuntu-bwrap";
const CONCLUSION_23: &str = "conclusion/23";

pub(super) struct LeafReceipt {
    pub(super) passed: bool,
    /// Launcher identity and the worker's deck. The cold digest includes this.
    pub(super) detail: String,
}

/// Launches `code` over this leaf's texts. The returned detail is the receipt
/// the cold denominator hashes.
pub(super) fn launch_leaf(
    name: &str,
    code: &str,
    facts: &[String],
    projected: &[String],
    canonical: &[String],
) -> Result<LeafReceipt, String> {
    let sealed = code_for(facts.iter().map(String::as_str)).to_owned();
    let body = format!("{}{}", frame_texts(projected), frame_texts(canonical));
    let (projected_back, canonical_back) =
        split_text_lists(&body).ok_or("proof body did not round-trip")?;
    if projected_back != projected || canonical_back != canonical {
        return Err("proof body did not round-trip".to_owned());
    }
    let receipt = {
        let mut slot = session()?;
        let session = slot.as_mut().ok_or("worker session")?;
        session.call(code, &sealed, &body)?
    };
    if receipt.launcher_id != WORKER {
        return Err(format!("launcher {}", receipt.launcher_id));
    }
    let expected = evaluate(code, projected);
    if receipt.exit_code == 0 && !receipt.stdout.contains(&expected) {
        return Err(format!("sealed stdout {}", receipt.stdout));
    }
    if name == CONCLUSION_23 {
        let changed = format!("{code}\nchanged");
        let altered = {
            let mut slot = session()?;
            let session = slot.as_mut().ok_or("worker session")?;
            session.call(&changed, &sealed, &body)?
        };
        if altered.launcher_id != WORKER
            || altered.exit_code != 9
            || !altered.stdout.contains("changed program")
        {
            return Err(format!(
                "changed exit {} stdout {}",
                altered.exit_code, altered.stdout
            ));
        }
    }
    Ok(LeafReceipt {
        passed: receipt.exit_code == 0,
        detail: format!("{}\n{}", receipt.launcher_id, receipt.stdout),
    })
}

struct ProofReceipt {
    launcher_id: String,
    exit_code: i32,
    stdout: String,
}

struct Session {
    stdin: ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    child: Child,
}

fn session() -> Result<std::sync::MutexGuard<'static, Option<Session>>, String> {
    static SLOT: Mutex<Option<Session>> = Mutex::new(None);
    let mut guard = SLOT.lock().map_err(|_| "worker session lock".to_owned())?;
    if guard.is_none() {
        *guard = Some(Session::start()?);
    }
    Ok(guard)
}

impl Session {
    fn start() -> Result<Self, String> {
        let proof = existing_file(PathBuf::from(env!("SIM_WORLD_PROOF_BIN")))?;
        let worker = worker_program()?;
        let root = work_root(proof.parent().ok_or("proof program has no directory")?)?;
        let mut child = Command::new(&worker)
            .arg("--serve")
            .arg(&proof)
            .arg(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("worker program: {error}"))?;
        let stdin = child.stdin.take().ok_or("worker stdin")?;
        let stdout = child.stdout.take().ok_or("worker stdout")?;
        Ok(Self {
            stdin,
            stdout: BufReader::new(stdout),
            child,
        })
    }

    fn call(&mut self, program: &str, sealed: &str, body: &str) -> Result<ProofReceipt, String> {
        self.stdin
            .write_all(b"PROOF\n")
            .and_then(|()| write_blob(&mut self.stdin, program))
            .and_then(|()| write_blob(&mut self.stdin, sealed))
            .and_then(|()| write_blob(&mut self.stdin, body))
            .and_then(|()| self.stdin.flush())
            .map_err(|error| format!("worker request: {error}"))?;
        let status = read_line(&mut self.stdout)?;
        if status == "ERR" {
            return Err(read_blob(&mut self.stdout)?);
        }
        if status != "OK" {
            return Err(format!("worker status {status}"));
        }
        let launcher_id = read_line(&mut self.stdout)?;
        let exit_code = read_line(&mut self.stdout)?
            .parse()
            .map_err(|error| format!("worker exit: {error}"))?;
        let stdout = read_blob(&mut self.stdout)?;
        if self
            .child
            .try_wait()
            .map_err(|error| error.to_string())?
            .is_some()
        {
            return Err("worker program exited".to_owned());
        }
        Ok(ProofReceipt {
            launcher_id,
            exit_code,
            stdout,
        })
    }
}

fn write_blob(out: &mut impl Write, text: &str) -> std::io::Result<()> {
    writeln!(out, "{}", text.len())?;
    out.write_all(text.as_bytes())
}

fn read_line(input: &mut impl BufRead) -> Result<String, String> {
    let mut line = String::new();
    let count = input
        .read_line(&mut line)
        .map_err(|error| format!("worker response: {error}"))?;
    if count == 0 {
        return Err("worker response ended".to_owned());
    }
    Ok(line.trim_end_matches(['\n', '\r']).to_owned())
}

fn read_blob(input: &mut impl BufRead) -> Result<String, String> {
    let len: usize = read_line(input)?
        .parse()
        .map_err(|error| format!("worker length: {error}"))?;
    let mut bytes = vec![0; len];
    input
        .read_exact(&mut bytes)
        .map_err(|error| format!("worker body: {error}"))?;
    String::from_utf8(bytes).map_err(|error| format!("worker utf8: {error}"))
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

fn work_root(parent: &Path) -> Result<PathBuf, String> {
    let text = parent.to_string_lossy();
    if text.starts_with("/tmp") || text.starts_with("/dev/shm") || text.starts_with("/run/") {
        return Err("proof work is not on a retained disk".to_owned());
    }
    let dir = parent.join(format!("catalog-session-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::super::eval::PROOF_ALPHA;

    #[test]
    fn a_pure_leaf_launches_through_the_ubuntu_worker() {
        let facts = ["stable/23".to_owned(), "change/proof-code-alpha".to_owned()];
        let texts = ["stable line".to_owned()];
        let receipt = super::launch_leaf("conclusion/23", PROOF_ALPHA, &facts, &texts, &texts)
            .expect("ubuntu worker");
        assert!(receipt.passed);
        assert!(
            receipt
                .detail
                .starts_with("platform/sandbox/ubuntu-bwrap\n")
        );
        assert!(receipt.detail.contains("alpha binds"));
        assert!(receipt.detail.contains("stable line"));
    }
}
