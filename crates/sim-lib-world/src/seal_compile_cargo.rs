// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The packaged locked check runs the compiler in the admitted cargo home.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::run_locked_check;

static TEMP: AtomicU64 = AtomicU64::new(0);

struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new() -> Self {
        let n = TEMP.fetch_add(1, Ordering::Relaxed);
        let base = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"));
        let root = base.join(format!("seal-cargo-probe-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("scratch");
        Self { root }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn plant_compiler(scratch: &Scratch, status: i32) -> (PathBuf, PathBuf, PathBuf) {
    let cargo_home = scratch.path("cargo-home");
    let rustup = scratch.path("rustup");
    let package = scratch.path("package");
    fs::create_dir_all(rustup.join("toolchains")).expect("toolchains");
    fs::create_dir_all(cargo_home.join("bin")).expect("bin");
    fs::create_dir_all(&package).expect("package");
    fs::write(
        package.join("Cargo.toml"),
        "[package]\nname = \"sim-lib-world\"\nversion = \"0.0.0\"\n",
    )
    .expect("manifest");
    let marker = scratch.path("marker");
    let script = format!(
        "#!/bin/sh\npwd -P > {marker:?}\nprintf '%s\\n' \"$CARGO_HOME\" >> {marker:?}\nprintf '%s\\n' \"$RUSTUP_HOME\" >> {marker:?}\nprintf '%s\\n' \"$CARGO_TARGET_DIR\" >> {marker:?}\nprintf '%s\\n' \"$*\" >> {marker:?}\nexit {status}\n"
    );
    let program = cargo_home.join("bin").join("cargo");
    fs::write(&program, script).expect("compiler");
    let mut permissions = fs::metadata(&program).expect("meta").permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(0o755);
    }
    fs::set_permissions(&program, permissions).expect("mode");
    (cargo_home, rustup, marker)
}

fn recorded(marker: &Path) -> Vec<String> {
    fs::read_to_string(marker)
        .expect("marker")
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn an_admitted_cargo_home_runs_its_own_compiler() {
    let scratch = Scratch::new();
    let (cargo_home, rustup, marker) = plant_compiler(&scratch, 0);
    let package = scratch.path("package");
    let target = scratch.path("target");
    let status = run_locked_check(&package, &target, Some(&cargo_home)).expect("spawn");
    assert_eq!(status, 0);
    let lines = recorded(&marker);
    assert_eq!(
        lines[0],
        package
            .canonicalize()
            .expect("package")
            .display()
            .to_string()
    );
    assert_eq!(lines[1], cargo_home.display().to_string());
    assert_eq!(lines[2], rustup.display().to_string());
    assert_eq!(lines[3], target.display().to_string());
    assert_eq!(
        lines[4],
        "check -p sim-lib-world --locked --offline --quiet"
    );
}

#[test]
fn a_failing_admitted_compiler_returns_its_status() {
    let scratch = Scratch::new();
    let (cargo_home, _, marker) = plant_compiler(&scratch, 2);
    let status = run_locked_check(
        &scratch.path("package"),
        &scratch.path("target"),
        Some(&cargo_home),
    )
    .expect("spawn");
    assert_eq!(status, 2);
    assert!(marker.is_file());
}

#[test]
fn a_missing_manifest_refuses_before_the_admitted_compiler() {
    let scratch = Scratch::new();
    let (cargo_home, _, marker) = plant_compiler(&scratch, 0);
    fs::remove_file(scratch.path("package").join("Cargo.toml")).expect("remove");
    let status = run_locked_check(
        &scratch.path("package"),
        &scratch.path("target"),
        Some(&cargo_home),
    );
    assert!(status.is_err());
    assert!(!marker.is_file());
}
