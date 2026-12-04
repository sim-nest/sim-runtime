// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Proof program the Ubuntu worker launches for one pure leaf.
//!
//! The process reads the program, the sealed program, and one body from
//! the input directory. It evaluates both programs and exits 0 when the
//! decks match and every projected text is present. An empty projected
//! text is a missing claim.

#[path = "prove_eval.rs"]
mod eval;

use std::io::Write;
use std::process::exit;

fn main() {
    let program = read("/input/check");
    let sealed = read("/input/sealed");
    let body = read("/input/body");
    let Some((projected, canonical)) = eval::split_text_lists(&body) else {
        exit(9);
    };
    let actual = eval::evaluate(&program, &projected);
    let expected = eval::evaluate(&sealed, &canonical);
    let mut stdout = std::io::stdout();
    let wrote = stdout.write_all(actual.as_bytes()).and_then(|()| stdout.write_all(b"\n"));
    if wrote.and_then(|()| stdout.flush()).is_err() {
        exit(9);
    }
    let claims_present = projected.iter().all(|text| !text.is_empty());
    exit(if actual == expected && claims_present { 0 } else { 9 });
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| {
        let mut stderr = std::io::stderr();
        let _ = stderr.write_all(format!("{path}: {error}\n").as_bytes());
        let _ = stderr.flush();
        exit(9);
    })
}
