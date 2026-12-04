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
    println!("cargo:rerun-if-changed=build/proof_bin.rs");
    let status = Command::new(&rustc)
        .arg("--edition=2024")
        .arg(&source)
        .arg("-o")
        .arg(&dest)
        .status()
        .unwrap_or_else(|error| panic!("run {rustc}: {error}"));
    assert!(status.success(), "proof program compile failed");
    println!("cargo:rustc-env=SIM_WORLD_PROOF_BIN={}", dest.display());
}
