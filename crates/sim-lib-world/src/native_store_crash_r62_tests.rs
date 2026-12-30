// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! At the crash, the packet allows only replies the
//! caller's obligation permits. A re-delivery
//! paused after its switch with the primary head
//! lost refuses its owed reply and preserves the
//! genuine lost-A finding; the backup is not
//! consumed. Restoring the head from the backup -
//! the prior seal - permits settling again.

use std::fs;
use std::os::unix::fs::PermissionsExt;

fn backup(dir: &std::path::Path) {
    for part in ["ledger", "head", "seal"] {
        fs::copy(dir.join(part), dir.join(format!("{part}.bak"))).expect(part);
        fs::set_permissions(
            dir.join(format!("{part}.bak")),
            PermissionsExt::from_mode(0o600),
        )
        .expect("mode");
    }
}

#[test]
fn crash_after_switch_with_primary_lost_preserves_the_finding() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::super::super::print_record(
                &crate::deliver::catalog("native").expect("delivery"),
            );
            return;
        }
        Some("fixed") => {
            super::super::super::print_record(
                &crate::deliver::catalog("native-fixed").expect("fixed"),
            );
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::generation_tests::succession::crash_r62::crash_after_switch_with_primary_lost_preserves_the_finding";
    let dir = super::super::super::scratch("r62-crash-primary-lost");
    let first = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&first, "noop"),
        "false",
        "{first}"
    );
    backup(&dir);
    // Force a re-delivery and pause it after its
    // switch, before its owed reply.
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let mut paused = super::PauseChild::spawn(
        &dir,
        name,
        "cooperate-finish-arrived-0",
        &[("SIM_WORLD_NATIVE_COOPERATE_FINISH", "1")],
    );
    paused.wait_arrived();
    // The primary head is lost at the crash. The
    // owed reply must refuse and preserve the
    // finding; the backup is not consumed.
    fs::remove_file(dir.join("head")).expect("head");
    fs::write(dir.join("cooperate-finish-release"), b"1").expect("release");
    let resumed = super::super::super::fact(&paused.finish());
    assert_eq!(
        super::super::super::value(&resumed, "reason"),
        "native-unretained",
        "{resumed}"
    );
    assert!(
        fs::symlink_metadata(dir.join("head")).is_err(),
        "the head was restored by the refusal"
    );
    assert!(
        fs::read(dir.join("head.bak")).is_ok(),
        "the backup was consumed by the refusal"
    );
    assert!(
        fs::read(dir.join("repair-deliver-native"))
            .expect("repair record")
            .starts_with(b"open "),
        "the residual was settled instead of owed to the next worker"
    );
    let cold = super::super::super::fact(&super::super::super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::super::super::value(&cold, "reason"),
        "native-uncommitted",
        "{cold}"
    );
    // The revised instruction permits the prior
    // seal: restoring the head from the backup
    // settles again.
    fs::copy(dir.join("head.bak"), dir.join("head")).expect("restore head");
    let recovered = super::super::super::fact(&super::super::super::spawn(&dir, "native", name));
    assert_eq!(
        super::super::super::value(&recovered, "noop"),
        "false",
        "{recovered}"
    );
    let cold = super::super::super::fact(&super::super::super::spawn(&dir, "fixed", name));
    assert_eq!(super::super::super::value(&cold, "noop"), "true", "{cold}");
    fs::remove_dir_all(&dir).expect("scratch");
}
