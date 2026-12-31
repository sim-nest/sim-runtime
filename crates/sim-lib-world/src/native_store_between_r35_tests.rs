// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::path::Path;

fn assert_cold_recovers_a(dir: &Path, name: &str) {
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
fn publication_entering_between_check_and_finish() {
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
    let name = "converge::native_store::tests::reject_tests::between_r35::publication_entering_between_check_and_finish";
    // A rival open enters the interval between the
    // last check and the finish: the attempt refuses,
    // B's open is preserved, and the cold reader
    // refuses; a clean retry settles and cold recovers
    // A's original.
    let dir = super::super::scratch("between-rival");
    let injected = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_RIVAL_REPAIR", "1")],
    ));
    assert_eq!(
        super::super::value(&injected, "reason"),
        "native-unretained",
        "{injected}"
    );
    assert_eq!(
        fs::read(dir.join("repair-deliver-native")).expect("rival open"),
        b"open 9\n"
    );
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    let retry = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&retry, "tag"),
        "world/deliver-v1",
        "{retry}"
    );
    assert_eq!(super::super::value(&retry, "noop"), "false", "{retry}");
    assert_cold_recovers_a(&dir, name);
    fs::remove_dir_all(&dir).expect("scratch");
    // B's publication replaces the primary head and
    // seal in the interval: the attempt refuses, the
    // primary stays absent, and the cold reader
    // refuses; a clean retry installs and cold
    // recovers A's original.
    let dir = super::super::scratch("between-drop-primary");
    let injected = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_DROP_PRIMARY", "1")],
    ));
    assert_eq!(
        super::super::value(&injected, "reason"),
        "native-unretained",
        "{injected}"
    );
    assert!(!dir.join("head").exists(), "the head remained");
    assert!(!dir.join("seal").exists(), "the seal remained");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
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
