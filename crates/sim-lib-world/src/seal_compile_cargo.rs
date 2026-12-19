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
        let base = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"));
        Self::at(base.join(format!(
            "seal-cargo-probe-{}-{}",
            std::process::id(),
            TEMP.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn relative() -> Self {
        Self::at(PathBuf::from("target").join(format!(
            "seal-cargo-rel-{}-{}",
            std::process::id(),
            TEMP.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn at(root: PathBuf) -> Self {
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
    let marker_for_script = std::env::current_dir().expect("cwd").join(&marker);
    let script = format!(
        "#!/bin/sh\npwd -P > {marker_for_script:?}\nprintf '%s\\n' \"$CARGO_HOME\" >> {marker_for_script:?}\nprintf '%s\\n' \"$RUSTUP_HOME\" >> {marker_for_script:?}\nprintf '%s\\n' \"$CARGO_TARGET_DIR\" >> {marker_for_script:?}\nprintf '%s\\n' \"$*\" >> {marker_for_script:?}\nexit {status}\n"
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
    assert_eq!(
        lines[1],
        cargo_home
            .canonicalize()
            .expect("home")
            .display()
            .to_string()
    );
    assert_eq!(
        lines[2],
        rustup.canonicalize().expect("rustup").display().to_string()
    );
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

#[test]
fn a_relative_cargo_home_runs_its_own_compiler() {
    let scratch = Scratch::relative();
    let (cargo_home, rustup, marker) = plant_compiler(&scratch, 0);
    assert!(cargo_home.is_relative());
    let package = scratch.path("package");
    let target = scratch.path("target");
    let selected = super::compiler(Some(&cargo_home));
    assert!(selected.is_absolute());
    assert_eq!(
        selected,
        cargo_home
            .join("bin")
            .join("cargo")
            .canonicalize()
            .expect("compiler")
    );
    let status = run_locked_check(&package, &target, Some(&cargo_home)).expect("spawn");
    assert_eq!(status, 0);
    let lines = recorded(&marker);
    assert_eq!(
        lines[1],
        cargo_home
            .canonicalize()
            .expect("home")
            .display()
            .to_string()
    );
    assert_eq!(
        lines[2],
        rustup.canonicalize().expect("rustup").display().to_string()
    );
    assert_eq!(
        lines[4],
        "check -p sim-lib-world --locked --offline --quiet"
    );
}

#[test]
fn a_directory_at_bin_cargo_stays_off_the_path_compiler() {
    let scratch = Scratch::new();
    let (cargo_home, _, marker) = plant_compiler(&scratch, 0);
    let program = cargo_home.join("bin").join("cargo");
    fs::remove_file(&program).expect("remove");
    fs::create_dir(&program).expect("directory");
    let selected = super::compiler(Some(&cargo_home));
    assert!(selected.is_absolute());
    assert!(selected.is_dir());
    assert_eq!(selected, program.canonicalize().expect("directory"));
    let status = run_locked_check(
        &scratch.path("package"),
        &scratch.path("target"),
        Some(&cargo_home),
    );
    assert!(status.is_err());
    assert!(!marker.is_file());
}

#[test]
fn a_home_without_bin_cargo_keeps_the_path_name() {
    let scratch = Scratch::new();
    let cargo_home = scratch.path("cargo-home");
    fs::create_dir_all(&cargo_home).expect("home");
    assert_eq!(super::compiler(Some(&cargo_home)), PathBuf::from("cargo"));
}

#[test]
fn a_cargo_proxy_symlink_keeps_the_cargo_name() {
    let scratch = Scratch::new();
    let cargo_home = scratch.path("cargo-home");
    let bin = cargo_home.join("bin");
    fs::create_dir_all(&bin).expect("bin");
    let rustup_bin = bin.join("rustup");
    fs::write(&rustup_bin, "#!/bin/sh\nprintf '%s\\n' \"$0\"\n").expect("script");
    let mut permissions = fs::metadata(&rustup_bin).expect("meta").permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(0o755);
    }
    fs::set_permissions(&rustup_bin, permissions).expect("mode");
    #[cfg(unix)]
    std::os::unix::fs::symlink("rustup", bin.join("cargo")).expect("link");
    let selected = super::compiler(Some(&cargo_home));
    assert_eq!(selected.file_name(), Some(std::ffi::OsStr::new("cargo")));
    let resolved = fs::canonicalize(&selected).expect("resolved");
    assert_eq!(resolved.file_name(), Some(std::ffi::OsStr::new("rustup")));
    assert_ne!(selected, resolved);
    let proxy = std::process::Command::new(&selected)
        .output()
        .expect("proxy");
    assert!(proxy.status.success(), "{proxy:?}");
    let proxy_name = String::from_utf8(proxy.stdout).expect("utf8");
    assert!(proxy_name.trim_end().ends_with("/cargo"), "{proxy_name}");
    let direct = std::process::Command::new(&resolved)
        .output()
        .expect("direct");
    assert!(direct.status.success(), "{direct:?}");
    let direct_name = String::from_utf8(direct.stdout).expect("utf8");
    assert!(direct_name.trim_end().ends_with("/rustup"), "{direct_name}");
}

struct SearchRestore {
    path: PathBuf,
}

impl Drop for SearchRestore {
    fn drop(&mut self) {
        let Ok(meta) = fs::metadata(&self.path) else {
            return;
        };
        let mut permissions = meta.permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o755);
        }
        let _ = fs::set_permissions(&self.path, permissions);
    }
}

#[test]
fn an_unsearchable_bin_keeps_its_compiler() {
    let scratch = Scratch::new();
    let (cargo_home, _, marker) = plant_compiler(&scratch, 0);
    let bin = cargo_home.join("bin");
    let program = bin.join("cargo");
    let mut permissions = fs::metadata(&bin).expect("bin").permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(0o000);
    }
    fs::set_permissions(&bin, permissions).expect("seal");
    let _restore = SearchRestore { path: bin };
    let lookup = program.symlink_metadata().expect_err("sealed");
    assert_eq!(lookup.kind(), std::io::ErrorKind::PermissionDenied);
    let selected = super::compiler(Some(&cargo_home));
    assert_ne!(selected, PathBuf::from("cargo"));
    assert!(selected.ends_with(Path::new("bin").join("cargo")));
    let status = run_locked_check(
        &scratch.path("package"),
        &scratch.path("target"),
        Some(&cargo_home),
    );
    assert!(status.is_err());
    assert!(!marker.is_file());
}
