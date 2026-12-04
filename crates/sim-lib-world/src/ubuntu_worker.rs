// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ubuntu bubblewrap worker compiled next to the proof program.
//!
//! `--serve PROOF ROOT` reads one proof request at a time and launches that
//! proof through `/usr/bin/bwrap`. The launcher identity is
//! `platform/sandbox/ubuntu-bwrap`. A missing membrane fails the request.

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const LAUNCHER: &str = "platform/sandbox/ubuntu-bwrap";
const BWRAP: &str = "/usr/bin/bwrap";
const PRLIMIT: &str = "/usr/bin/prlimit";
const OUTPUT_LIMIT: usize = 1024 * 1024;
const WALL: Duration = Duration::from_millis(120_000);

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(mode) = args.next() else {
        fail("serve mode is missing");
    };
    if mode != "--serve" {
        fail("request is not serve");
    }
    let Some(proof) = args.next() else {
        fail("proof program is missing");
    };
    let Some(root) = args.next() else {
        fail("work directory is missing");
    };
    serve(Path::new(&proof), Path::new(&root));
}

fn serve(proof: &Path, root: &Path) -> ! {
    let mut input = BufReader::new(std::io::stdin());
    let mut stdout = std::io::stdout();
    let mut job = 0u64;
    loop {
        let line = match read_line(&mut input) {
            Ok(line) => line,
            Err(error) => respond_err(&mut stdout, &error),
        };
        if line.is_empty() || line == "END" {
            std::process::exit(0);
        }
        if line != "PROOF" {
            respond_err(&mut stdout, "request is not a proof");
        }
        let program = match read_blob(&mut input) {
            Ok(text) => text,
            Err(error) => respond_err(&mut stdout, &error),
        };
        let sealed = match read_blob(&mut input) {
            Ok(text) => text,
            Err(error) => respond_err(&mut stdout, &error),
        };
        let body = match read_blob(&mut input) {
            Ok(text) => text,
            Err(error) => respond_err(&mut stdout, &error),
        };
        job = job.saturating_add(1);
        let work = root.join(format!("job-{job}"));
        match launch(&work, proof, &program, &sealed, &body) {
            Ok((exit_code, output)) => {
                let _ = fs::remove_dir_all(&work);
                if write_ok(&mut stdout, exit_code, &output).is_err() {
                    std::process::exit(2);
                }
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&work);
                respond_err(&mut stdout, &error);
            }
        }
    }
}

fn launch(
    work: &Path,
    proof: &Path,
    program: &str,
    sealed: &str,
    body: &str,
) -> Result<(i32, String), String> {
    if !Path::new(BWRAP).is_file() {
        return Err("bubblewrap is unavailable".to_owned());
    }
    if !Path::new(PRLIMIT).is_file() {
        return Err("prlimit is unavailable".to_owned());
    }
    let proof = canonical_file(proof)?;
    let input = work.join("input");
    fs::create_dir_all(&input).map_err(|error| error.to_string())?;
    fs::write(input.join("check"), program).map_err(|error| error.to_string())?;
    fs::write(input.join("sealed"), sealed).map_err(|error| error.to_string())?;
    fs::write(input.join("body"), body).map_err(|error| error.to_string())?;
    let libraries = extra_libraries(&proof)?;
    let mut command = Command::new(BWRAP);
    command.args([
        "--die-with-parent",
        "--new-session",
        "--unshare-all",
        "--unshare-net",
        "--clearenv",
        "--tmpfs",
        "/",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--dir",
        "/work",
        "--chdir",
        "/work",
        "--ro-bind",
    ]);
    command.arg(&proof).arg("/sim-program");
    command.args(["--ro-bind"]).arg(PRLIMIT).arg("/sim-prlimit");
    bind(&mut command, &input, "/input")?;
    bind(&mut command, Path::new("/usr"), "/usr")?;
    bind(&mut command, Path::new("/lib"), "/lib")?;
    bind(&mut command, Path::new("/lib64"), "/lib64")?;
    for directory in &libraries {
        let guest = directory.to_string_lossy().into_owned();
        bind(&mut command, directory, &guest)?;
    }
    command
        .args(["--", "/sim-prlimit"])
        .args([
            "--cpu=60",
            "--as=8589934592",
            "--nproc=64",
            "--fsize=16777216",
        ])
        .args(["--", "/sim-program", "run"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("bubblewrap spawn failed: {error}"))?;
    let code = wait_child(&mut child)?;
    let stdout =
        String::from_utf8(take_pipe(child.stdout.take())?).map_err(|error| error.to_string())?;
    let _stderr = take_pipe(child.stderr.take())?;
    Ok((code, stdout))
}

fn wait_child(child: &mut std::process::Child) -> Result<i32, String> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return status
                .code()
                .ok_or_else(|| "proof stopped by a signal".to_owned());
        }
        if started.elapsed() > WALL {
            let _ = child.kill();
            let _ = child.wait();
            return Err("proof wall time exceeded".to_owned());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn take_pipe(pipe: Option<impl Read>) -> Result<Vec<u8>, String> {
    let mut pipe = pipe.ok_or("proof pipe")?;
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 8192];
    loop {
        let count = pipe.read(&mut chunk).map_err(|error| error.to_string())?;
        if count == 0 {
            return Ok(bytes);
        }
        if bytes.len().saturating_add(count) > OUTPUT_LIMIT {
            return Err("proof output exceeded the limit".to_owned());
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
}

fn bind(command: &mut Command, source: &Path, guest: &str) -> Result<(), String> {
    let source = canonical(source)?;
    command.arg("--ro-bind").arg(source).arg(guest);
    Ok(())
}

fn extra_libraries(binary: &Path) -> Result<Vec<PathBuf>, String> {
    let mut extra = Vec::new();
    for directory in library_dirs(binary)? {
        let text = directory.to_string_lossy();
        let covered = text == "/usr"
            || text.starts_with("/usr/")
            || text == "/lib"
            || text.starts_with("/lib/")
            || text == "/lib64"
            || text.starts_with("/lib64/");
        if !covered {
            extra.push(directory);
        }
    }
    Ok(extra)
}

fn library_dirs(binary: &Path) -> Result<Vec<PathBuf>, String> {
    let output = Command::new("ldd")
        .arg(binary)
        .env("LC_ALL", "C")
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "ldd exited {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut seen = BTreeSet::new();
    let mut dirs = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("linux-vdso") {
            continue;
        }
        if line.contains("not found") {
            return Err(format!("proof binary is missing a library: {line}"));
        }
        let path = if let Some((_, rest)) = line.split_once(" => ") {
            rest.split_whitespace().next().unwrap_or("")
        } else {
            line.split_whitespace().next().unwrap_or("")
        };
        if !path.starts_with('/') {
            continue;
        }
        let parent = Path::new(path)
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .ok_or_else(|| format!("library has no directory: {path}"))?;
        if parent == Path::new("/") {
            return Err(format!("library directory is the host root: {path}"));
        }
        if seen.insert(parent.to_path_buf()) {
            dirs.push(parent.to_path_buf());
        }
    }
    if dirs.is_empty() {
        return Err("proof binary exposes no library directories".to_owned());
    }
    Ok(dirs)
}

fn canonical(path: &Path) -> Result<PathBuf, String> {
    path.canonicalize()
        .map_err(|error| format!("declared mount unavailable: {error}"))
}

fn canonical_file(path: &Path) -> Result<PathBuf, String> {
    let path = canonical(path)?;
    if path.is_file() {
        Ok(path)
    } else {
        Err("authorized program is not a file".to_owned())
    }
}

fn write_ok(stdout: &mut impl Write, exit_code: i32, output: &str) -> std::io::Result<()> {
    writeln!(stdout, "OK")?;
    writeln!(stdout, "{LAUNCHER}")?;
    writeln!(stdout, "{exit_code}")?;
    writeln!(stdout, "{}", output.len())?;
    stdout.write_all(output.as_bytes())?;
    stdout.flush()
}

fn respond_err(stdout: &mut impl Write, detail: &str) -> ! {
    let _ = writeln!(stdout, "ERR");
    let _ = writeln!(stdout, "{}", detail.len());
    let _ = stdout.write_all(detail.as_bytes());
    let _ = stdout.flush();
    std::process::exit(2);
}

fn read_line(input: &mut impl BufRead) -> Result<String, String> {
    let mut line = String::new();
    let count = input
        .read_line(&mut line)
        .map_err(|error| format!("request: {error}"))?;
    if count == 0 {
        return Ok(String::new());
    }
    Ok(line.trim_end_matches(['\n', '\r']).to_owned())
}

fn read_blob(input: &mut impl BufRead) -> Result<String, String> {
    let len: usize = read_line(input)?
        .parse()
        .map_err(|error| format!("length: {error}"))?;
    let mut bytes = vec![0; len];
    input
        .read_exact(&mut bytes)
        .map_err(|error| format!("body: {error}"))?;
    String::from_utf8(bytes).map_err(|error| format!("utf8: {error}"))
}

fn fail(detail: &str) -> ! {
    let _ = writeln!(std::io::stderr(), "{detail}");
    std::process::exit(2);
}
