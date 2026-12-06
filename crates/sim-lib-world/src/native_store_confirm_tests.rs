// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::MetadataExt;

#[test]
fn a_failed_final_view_is_not_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_failed_final_view_is_not_zero_work";
    let dir = super::scratch("final-view");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_FINAL_VIEW", "1"),
            ("SIM_WORLD_NATIVE_MARK_WITHDRAW_SYNC", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    assert_eq!(
        fs::read(dir.join("withdraw-synced")).expect("synced"),
        b"synced\n"
    );
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_head_stays_when_the_lock_detaches_before_withdraw() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_head_stays_when_the_lock_detaches_before_withdraw";
    let dir = super::scratch("withdraw-lock");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_PUBLISHED_LEDGER", "1"),
            ("SIM_WORLD_NATIVE_DETACH_BEFORE_HEAD_WITHDRAW", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(dir.join("head").exists());
    assert!(!dir.join("seal").exists());
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_seal_stays_when_recover_loses_the_lock() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") | Some("honest") => {
            let case = std::env::var("SIM_WORLD_NATIVE_CHILD").expect("child");
            super::print_record(&crate::converge::run(&case).expect("case"));
            return;
        }
        Some("native") => {
            super::print_record(&crate::converge::run("native").expect("native"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_seal_stays_when_recover_loses_the_lock";
    let dir = super::scratch("recover-lock");
    let preserved = super::fact(&super::spawn(&dir, "preserve", name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let seal = dir.join("seal");
    let inode = fs::metadata(&seal).expect("seal").ino();
    let failed = super::fact(&super::spawn_env(
        &dir,
        "honest",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_HEAD_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_RESTORE", "1"),
            ("SIM_WORLD_NATIVE_DETACH_BEFORE_RECOVER_SEAL", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::metadata(&seal).expect("seal").ino(), inode);
    let native = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_held_stat_error_keeps_the_published_name() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::confirm::a_held_stat_error_keeps_the_published_name";
    let parent = super::scratch("held-stat");
    let dir = parent.join("state");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_HELD_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("cooperator")).expect("kept"), b"kept\n");
    let _ = fs::remove_dir_all(parent);
}
