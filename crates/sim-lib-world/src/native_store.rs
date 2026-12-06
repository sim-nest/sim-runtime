// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Durable committed cases for a later process.
//!
//! A converged law, a recovery, and a native delivery record their commit
//! under the native state directory. A later process observes that file and
//! does not run the law again. An early native case writes nothing. The
//! installed command uses the state directory under the home directory.
//! Tests use `SIM_WORLD_NATIVE_DIR` and do not write the home directory.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

const MARKER: &[u8] = b"committed\n";

/// Records one committed case. Missing configuration keeps the process memory.
///
/// A directory that is not a private directory, or a record that cannot be
/// flushed, returns false. The caller then reports that the case was not
/// retained.
pub(crate) fn note_committed(kind: &str, case: &str) -> bool {
    let Some(dir) = directory() else {
        return true;
    };
    if !token(kind) || !token(case) || !prepare(&dir) {
        return false;
    }
    let path = dir.join(format!("{kind}-{case}"));
    if file_ok(&path) {
        return true;
    }
    let temporary = dir.join(format!(".{kind}-{case}.tmp"));
    let wrote = write_marker(&temporary);
    if !wrote {
        let _ = fs::remove_file(&temporary);
        return false;
    }
    if fs::rename(&temporary, &path).is_err() {
        let _ = fs::remove_file(&temporary);
        return false;
    }
    if sync_dir(&dir) && file_ok(&path) {
        return true;
    }
    let _ = fs::remove_file(&path);
    false
}

/// Reports whether a different case of this kind is already committed.
pub(crate) fn other_committed(kind: &str, case: &str) -> bool {
    let Some(dir) = directory() else {
        return false;
    };
    if !token(kind) || !token(case) {
        return false;
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        return false;
    };
    let prefix = format!("{kind}-");
    entries.flatten().any(|entry| {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            return false;
        };
        let Some(found) = name.strip_prefix(&prefix) else {
            return false;
        };
        found != case && token(found) && file_ok(&entry.path())
    })
}

/// Reports whether this exact case is committed on disk.
pub(crate) fn has_committed(kind: &str, case: &str) -> bool {
    let Some(dir) = directory() else {
        return false;
    };
    token(kind) && token(case) && file_ok(&dir.join(format!("{kind}-{case}")))
}

fn directory() -> Option<PathBuf> {
    match std::env::var_os("SIM_WORLD_NATIVE_DIR") {
        Some(value) if !value.is_empty() => Some(PathBuf::from(value)),
        _ => production_directory(),
    }
}

#[cfg(test)]
fn production_directory() -> Option<PathBuf> {
    None
}

#[cfg(not(test))]
fn production_directory() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    let mut path = PathBuf::from(home);
    path.push(".local");
    path.push("state");
    path.push("sim");
    path.push("world-native");
    Some(path)
}

fn token(value: &str) -> bool {
    let mut bytes = value.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z'))
        && value.len() <= 32
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn prepare(dir: &Path) -> bool {
    if !dir.exists() {
        let mut builder = DirBuilder::new();
        builder.mode(0o700).recursive(true);
        if builder.create(dir).is_err() {
            return false;
        }
    }
    directory_ok(dir)
}

fn directory_ok(dir: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(dir) else {
        return false;
    };
    metadata.is_dir()
        && !metadata.file_type().is_symlink()
        && metadata.permissions().mode() & 0o022 == 0
}

fn write_marker(path: &Path) -> bool {
    let mut file = match OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
    {
        Ok(file) => file,
        Err(_) => return false,
    };
    file.write_all(MARKER).is_ok() && file.sync_all().is_ok()
}

fn sync_dir(dir: &Path) -> bool {
    File::open(dir).and_then(|file| file.sync_all()).is_ok()
}

fn file_ok(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    if !metadata.is_file()
        || metadata.file_type().is_symlink()
        || metadata.permissions().mode() & 0o022 != 0
    {
        return false;
    }
    fs::read(path).ok().as_deref() == Some(MARKER)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use sim_kernel::Datum;

    #[test]
    fn cold_converge_native_is_zero_work_in_a_later_process() {
        match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
            Some("preserve") => {
                print_record(&crate::converge::run("preserve").expect("preserve"));
                return;
            }
            Some("native") => {
                print_record(&crate::converge::run("native").expect("native"));
                return;
            }
            Some(other) => panic!("unexpected child {other}"),
            None => {}
        }
        let dir = scratch("converge");
        let preserved = spawn(
            &dir,
            "preserve",
            "converge::native_store::tests::cold_converge_native_is_zero_work_in_a_later_process",
        );
        let preserve_line = fact(&preserved);
        assert_eq!(value(&preserve_line, "tag"), "world/converge-v1");
        assert_ne!(value(&preserve_line, "invokes"), "0");
        assert_eq!(
            fs::read(dir.join("converge-preserve")).expect("marker"),
            b"committed\n"
        );
        let native = spawn(
            &dir,
            "native",
            "converge::native_store::tests::cold_converge_native_is_zero_work_in_a_later_process",
        );
        let native_line = fact(&native);
        assert_eq!(value(&native_line, "tag"), "world/converge-v1");
        assert_eq!(value(&native_line, "case"), "native");
        assert_eq!(value(&native_line, "invokes"), "0");
        assert_eq!(value(&native_line, "effects"), "0");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cold_recover_native_is_zero_work_in_a_later_process() {
        match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
            Some("admit") => {
                print_record(&crate::recover::run("admit").expect("admit"));
                return;
            }
            Some("native") => {
                print_record(&crate::recover::run("native").expect("native"));
                return;
            }
            Some(other) => panic!("unexpected child {other}"),
            None => {}
        }
        let dir = scratch("recover");
        let admitted = spawn(
            &dir,
            "admit",
            "converge::native_store::tests::cold_recover_native_is_zero_work_in_a_later_process",
        );
        let admit_line = fact(&admitted);
        assert_eq!(value(&admit_line, "tag"), "world/recover-v1");
        assert_ne!(value(&admit_line, "invokes"), "0");
        let native = spawn(
            &dir,
            "native",
            "converge::native_store::tests::cold_recover_native_is_zero_work_in_a_later_process",
        );
        let native_line = fact(&native);
        assert_eq!(value(&native_line, "tag"), "world/recover-v1");
        assert_eq!(value(&native_line, "case"), "native");
        assert_eq!(value(&native_line, "invokes"), "0");
        assert_eq!(value(&native_line, "effects"), "0");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cold_deliver_fixed_is_zero_work_in_a_later_process() {
        match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
            Some("native") => {
                print_record(&crate::deliver::catalog("native").expect("native delivery"));
                return;
            }
            Some("fixed") => {
                print_record(&crate::deliver::catalog("native-fixed").expect("fixed delivery"));
                return;
            }
            Some(other) => panic!("unexpected child {other}"),
            None => {}
        }
        let dir = scratch("deliver");
        let first = spawn(
            &dir,
            "native",
            "converge::native_store::tests::cold_deliver_fixed_is_zero_work_in_a_later_process",
        );
        let first_line = fact(&first);
        assert_eq!(value(&first_line, "tag"), "world/deliver-v1");
        assert_eq!(value(&first_line, "realization"), "native");
        assert_eq!(value(&first_line, "noop"), "false");
        let second = spawn(
            &dir,
            "fixed",
            "converge::native_store::tests::cold_deliver_fixed_is_zero_work_in_a_later_process",
        );
        let second_line = fact(&second);
        assert_eq!(value(&second_line, "tag"), "world/deliver-v1");
        assert_eq!(value(&second_line, "realization"), "native");
        assert_eq!(value(&second_line, "noop"), "true");
        assert_eq!(value(&second_line, "effects"), "0");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cold_early_native_writes_nothing() {
        match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
            Some("early") => {
                print_record(&crate::converge::run("native").expect("early native"));
                return;
            }
            Some(other) => panic!("unexpected child {other}"),
            None => {}
        }
        let dir = scratch("early");
        let early = spawn(
            &dir,
            "early",
            "converge::native_store::tests::cold_early_native_writes_nothing",
        );
        let line = fact(&early);
        assert_eq!(value(&line, "tag"), "world/converge-gap-v1");
        assert_eq!(value(&line, "reason"), "native-uncommitted");
        let entries = fs::read_dir(&dir)
            .expect("dir")
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| !name.starts_with('.'))
            })
            .count();
        assert_eq!(entries, 0);
        let _ = fs::remove_dir_all(dir);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sim-world-native-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("scratch");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
        dir
    }

    fn spawn(dir: &Path, role: &str, test: &str) -> String {
        let output = Command::new(std::env::current_exe().expect("test executable"))
            .args(["--exact", test, "--nocapture", "--test-threads=1"])
            .env("SIM_WORLD_NATIVE_CHILD", role)
            .env("SIM_WORLD_NATIVE_DIR", dir)
            .stdin(Stdio::null())
            .output()
            .expect("later process");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            output.status.success(),
            "later process failed\n{stdout}\n{stderr}"
        );
        stdout
    }

    fn fact(stdout: &str) -> String {
        let (_, rest) = stdout
            .split_once("NATIVE_RESULT ")
            .unwrap_or_else(|| panic!("missing native result\n{stdout}"));
        rest.lines().next().unwrap_or(rest).to_owned()
    }

    fn value<'a>(line: &'a str, key: &str) -> &'a str {
        line.split_whitespace()
            .find_map(|field| field.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("missing {key} in {line}"))
    }

    fn print_record(record: &Datum) {
        let tag = match record {
            Datum::Node { tag, .. } => tag.as_qualified_str(),
            _ => String::new(),
        };
        println!(
            "NATIVE_RESULT tag={tag} case={} invokes={} effects={} reason={} realization={} noop={}",
            text(record, "case"),
            number(record, "invokes"),
            number(record, "effects"),
            text(record, "reason"),
            text(record, "realization"),
            bool_text(record, "noop")
        );
    }

    fn text(record: &Datum, name: &str) -> String {
        match field(record, name) {
            Some(Datum::String(value)) => value.clone(),
            _ => "-".to_owned(),
        }
    }

    fn number(record: &Datum, name: &str) -> String {
        match field(record, name) {
            Some(Datum::Number(value)) => value.canonical.clone(),
            _ => "-".to_owned(),
        }
    }

    fn bool_text(record: &Datum, name: &str) -> String {
        match field(record, name) {
            Some(Datum::Bool(value)) => value.to_string(),
            _ => "-".to_owned(),
        }
    }

    fn field<'a>(record: &'a Datum, name: &str) -> Option<&'a Datum> {
        let Datum::Node { fields, .. } = record else {
            return None;
        };
        fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == name)
            .map(|(_, value)| value)
    }
}
