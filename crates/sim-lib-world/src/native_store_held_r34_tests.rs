// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

fn assert_cold_recovers_a(dir: &std::path::Path, name: &str) {
    let cold = super::super::fact(&super::super::spawn(dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    assert_eq!(super::super::value(&cold, "effects"), "0", "{cold}");
}

#[test]
fn generation_is_kept_when_a_held_read_recovers() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::reject_tests::held_r34::generation_is_kept_when_a_held_read_recovers";
    // A commits; unsealing the primary makes the next
    // writer publish the head through the held
    // decision, whose two reads must agree on the
    // generation A issued.
    let dir = super::super::scratch("generation-kept");
    let first = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&first, "tag"),
        "world/deliver-v1",
        "{first}"
    );
    assert_eq!(super::super::value(&first, "noop"), "false", "{first}");
    fs::remove_file(dir.join("seal")).expect("unseal");
    // Held read error: the first held read fails, so
    // the attempt refuses and publishes nothing.
    let failed = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1")],
    ));
    assert_eq!(
        super::super::value(&failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    assert!(!dir.join("seal").exists(), "the failed attempt resealed");
    // Restored I/O: the retry carries the generation
    // through both held reads and succeeds; the cold
    // reader recovers A.
    let retry = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&retry, "tag"),
        "world/deliver-v1",
        "{retry}"
    );
    assert_eq!(super::super::value(&retry, "noop"), "false", "{retry}");
    assert_cold_recovers_a(&dir, name);
    fs::remove_dir_all(&dir).expect("scratch");
    // A generation rewritten between the two held
    // reads changes the decision: the attempt refuses,
    // and restoring the issued generation recovers A.
    let dir = super::super::scratch("generation-rewritten");
    let first = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&first, "tag"),
        "world/deliver-v1",
        "{first}"
    );
    let issued_lock = fs::read(dir.join(".lock")).expect("issued lock bytes");
    fs::remove_file(dir.join("seal")).expect("unseal");
    let rewritten = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_REWRITE_GENERATION", "1")],
    ));
    assert_eq!(
        super::super::value(&rewritten, "reason"),
        "native-unretained",
        "{rewritten}"
    );
    fs::write(dir.join(".lock"), &issued_lock).expect("restore issued lock");
    let retry = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&retry, "tag"),
        "world/deliver-v1",
        "{retry}"
    );
    assert_eq!(super::super::value(&retry, "noop"), "false", "{retry}");
    assert_cold_recovers_a(&dir, name);
    fs::remove_dir_all(&dir).expect("scratch");
}
