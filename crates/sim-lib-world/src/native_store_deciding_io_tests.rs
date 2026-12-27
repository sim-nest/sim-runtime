// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[test]
fn fault_moves_to_the_io_that_decides_publication() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some("preserve") => {
            super::super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("admit") => {
            super::super::print_record(&crate::recover::run("admit").expect("admit"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::decision::deciding_io::fault_moves_to_the_io_that_decides_publication";
    // Deciding I/O: on a first install, a faulted seal
    // reread decides publication - the attempt refuses
    // and leaves no head or seal behind.
    let dir = super::super::scratch("decision-deciding-reread");
    let faulted = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SEAL_REREAD", "1")],
    ));
    assert_eq!(
        super::super::value(&faulted, "reason"),
        "native-unretained",
        "{faulted}"
    );
    assert!(
        !dir.join("head").exists(),
        "the faulted install left a head"
    );
    assert!(
        !dir.join("seal").exists(),
        "the faulted install left a seal"
    );
    let retry = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::value(&retry, "tag"),
        "world/deliver-v1",
        "{retry}"
    );
    assert_eq!(super::super::value(&retry, "noop"), "false", "{retry}");
    fs::remove_dir_all(&dir).expect("scratch");
    // Bystander I/O: on a settled delivery, the same
    // fault never reaches a deciding read - the attempt
    // succeeds and the cold reader credits it.
    let dir = super::super::scratch("decision-bystander-reread");
    super::deliver(&dir, name);
    let faulted = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SEAL_REREAD", "1")],
    ));
    assert_eq!(
        super::super::value(&faulted, "tag"),
        "world/deliver-v1",
        "{faulted}"
    );
    assert_eq!(super::super::value(&faulted, "noop"), "false", "{faulted}");
    let cold = super::super::fact(&super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::value(&cold, "tag"),
        "world/deliver-v1",
        "{cold}"
    );
    assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
    fs::remove_dir_all(&dir).expect("scratch");
}
