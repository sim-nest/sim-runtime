// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compiles the pure-leaf proof program next to this crate's build output.

use std::env;
use std::path::PathBuf;
use std::process::Command;

pub(super) fn compile() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".to_owned());
    let source = manifest.join("src/proof_main.rs");
    let dest = out.join("sim-world-proof");
    println!("cargo:rerun-if-changed=src/proof_main.rs");
    println!("cargo:rerun-if-changed=src/prove_eval.rs");
    println!("cargo:rerun-if-changed=src/ubuntu_worker.rs");
    println!("cargo:rerun-if-changed=build/proof_bin.rs");
    compile_bin(
        &rustc,
        &source,
        &dest,
        false,
        "proof program compile failed",
    );
    println!("cargo:rustc-env=SIM_WORLD_PROOF_BIN={}", dest.display());
    let worker_source = manifest.join("src/ubuntu_worker.rs");
    let worker = out.join("sim-world-ubuntu-worker");
    compile_bin(
        &rustc,
        &worker_source,
        &worker,
        true,
        "ubuntu worker compile failed",
    );
    println!(
        "cargo:rustc-env=SIM_WORLD_UBUNTU_WORKER={}",
        worker.display()
    );
}

fn compile_bin(rustc: &str, source: &PathBuf, dest: &PathBuf, deny_warnings: bool, failure: &str) {
    let mut command = Command::new(rustc);
    command.arg("--edition=2024");
    if deny_warnings {
        command.args(["-D", "warnings"]);
    }
    let status = command
        .arg(source)
        .arg("-o")
        .arg(dest)
        .status()
        .unwrap_or_else(|error| panic!("run {rustc}: {error}"));
    assert!(status.success(), "{failure}");
}
