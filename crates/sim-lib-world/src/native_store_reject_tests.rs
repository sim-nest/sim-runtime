// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;

#[path = "native_store_later_primary_tests.rs"]
mod later_primary;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

#[path = "native_store_generation_r32_tests.rs"]
mod generation_r32;

#[path = "native_store_held_r34_tests.rs"]
mod held_r34;

#[path = "native_store_between_r35_tests.rs"]
mod between_r35;

#[path = "native_store_separate_r40_tests.rs"]
mod separate_r40;

#[path = "native_store_credit_r41_tests.rs"]
mod credit_r41;

#[path = "native_store_plain_r43_tests.rs"]
mod plain_r43;

#[test]
fn older_lock_generation_is_not_zero_work() {
    if child_handled() {
        return;
    }
    let name = test_name("older_lock_generation_is_not_zero_work");
    let dir = super::scratch("older-lock");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    assert_ne!(super::value(&preserved, "invokes"), "0");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let staged = staged_payloads(&dir);
    rewrite_lock_generation(&dir);
    let refused = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&refused, "noop"), "true");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let admitted = super::fact(&super::spawn(&dir, "admit", &name));
    assert_eq!(super::value(&admitted, "tag"), "world/recover-gap-v1");
    assert_eq!(super::value(&admitted, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    assert_eq!(staged_payloads(&dir), staged);
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&again, "noop"), "true");
    assert_eq!(staged_payloads(&dir), staged);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_new_staged_generation_is_named_before_success() {
    if child_handled() {
        return;
    }
    let name = test_name("a_new_staged_generation_is_named_before_success");
    let dir = super::scratch("seal-aside");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    fs::rename(dir.join("seal"), dir.join("seal.aside")).expect("seal");
    let admitted = super::fact(&super::spawn(&dir, "admit", &name));
    assert_eq!(super::value(&admitted, "tag"), "world/recover-v1");
    let rewritten = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&rewritten, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&rewritten, "noop"), "false");
    let staged = staged_names(&dir);
    assert_eq!(staged.len(), 1);
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fixed, "noop"), "true");
    let repeated = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&repeated, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&repeated, "noop"), "false");
    assert_eq!(staged_names(&dir), staged);
    let still = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&still, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_receipt_sync_failure_keeps_done() {
    if child_handled() {
        return;
    }
    let name = test_name("a_receipt_sync_failure_keeps_done");
    let dir = super::scratch("sync-done");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    let repair = dir.join("repair-deliver-native");
    assert!(fs::read(&repair).expect("done").starts_with(b"done "));
    let _ = super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_RECEIPT_SYNC", "1")],
    );
    assert!(fs::read(&repair).expect("kept").starts_with(b"done "));
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_later_seal_miss_does_not_replace_primary() {
    if child_handled() {
        return;
    }
    let name = test_name("a_later_seal_miss_does_not_replace_primary");
    let dir = super::scratch("later-seal");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    let committed = snapshot(&dir);
    let _ = super::spawn_env(
        &dir,
        "preserve",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_LATER_PRIMARY", "1")],
    );
    assert_eq!(snapshot(&dir), committed);
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_refused_object_append_is_not_success() {
    if child_handled() {
        return;
    }
    let name = test_name("a_refused_object_append_is_not_success");
    let dir = super::scratch("append-refusal");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    fs::rename(dir.join("seal"), dir.join("seal.aside")).expect("seal");
    let admitted = super::fact(&super::spawn(&dir, "admit", &name));
    assert_eq!(super::value(&admitted, "tag"), "world/recover-v1");
    let objects = dir.join("caller/deliver/native/objects-v2");
    let before = directory_names(&objects);
    assert_eq!(before.len(), 1);
    let previous = fs::metadata(&objects).expect("objects").permissions();
    let mut frozen = previous.clone();
    frozen.set_mode(0o555);
    fs::set_permissions(&objects, frozen).expect("freeze");
    let refused = super::fact(&super::spawn(&dir, "native", &name));
    let after = directory_names(&objects);
    fs::set_permissions(&objects, previous).expect("restore");
    assert_eq!(super::value(&refused, "tag"), "world/deliver-gap-v1");
    assert_eq!(super::value(&refused, "reason"), "native-unretained");
    assert_eq!(after, before);
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_lost_acknowledgement_keeps_the_committed_generation() {
    if child_handled() {
        return;
    }
    let name = test_name("a_lost_acknowledgement_keeps_the_committed_generation");
    let dir = super::scratch("lost-ack");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    fs::rename(dir.join("seal"), dir.join("seal.aside")).expect("seal");
    let admitted = super::fact(&super::spawn(&dir, "admit", &name));
    assert_eq!(super::value(&admitted, "tag"), "world/recover-v1");
    let objects = dir.join("caller/deliver/native/objects-v2");
    let before = directory_names(&objects);
    let committed = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_LOSE_JOURNAL_ACK", "1")],
    ));
    assert_eq!(super::value(&committed, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&committed, "noop"), "false");
    let staged = staged_names(&dir);
    assert_eq!(staged.len(), 1);
    assert_eq!(directory_names(&objects).len(), before.len() + 1);
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&fixed, "noop"), "true");
    let repeated = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&repeated, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&repeated, "noop"), "false");
    assert_eq!(staged_names(&dir), staged);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn an_unreadable_seal_keeps_open_when_the_head_is_absent() {
    if child_handled() {
        return;
    }
    let name = test_name("an_unreadable_seal_keeps_open_when_the_head_is_absent");
    let dir = super::scratch("absent-head");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    for part in ["ledger", "head", "seal"] {
        let backup = dir.join(format!("{part}.bak"));
        fs::copy(dir.join(part), &backup).expect(part);
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).expect("mode");
    }
    fs::remove_file(dir.join("head")).expect("head");
    fs::set_permissions(dir.join("seal"), fs::Permissions::from_mode(0o000)).expect("seal");
    let journal = dir.join("caller/deliver/native");
    fs::remove_dir_all(&journal).expect("journal");
    fs::create_dir_all(&journal).expect("empty");
    fs::set_permissions(&journal, fs::Permissions::from_mode(0o700)).expect("mode");
    let failed = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    fs::set_permissions(dir.join("seal"), fs::Permissions::from_mode(0o600)).expect("seal");
    let repair = fs::read(dir.join("repair-deliver-native")).unwrap_or_default();
    assert!(
        repair.starts_with(b"open "),
        "cleanup removed open while the primary seal was unreadable"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_changed_lock_is_not_zero_work_after_another_writer() {
    if child_handled() {
        return;
    }
    let name = test_name("a_changed_lock_is_not_zero_work_after_another_writer");
    let dir = super::scratch("stale-lock-writer");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    assert_ne!(super::value(&preserved, "invokes"), "0");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let staged = staged_payloads(&dir);
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    rewrite_lock_generation(&dir);
    let wrote = super::fact(&super::spawn(&dir, "native", &name));
    assert_ne!(super::value(&wrote, "noop"), "true");
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    assert_eq!(staged_payloads(&dir), staged);
    let refused = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&refused, "noop"), "true");
    assert_eq!(staged_payloads(&dir), staged);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_backup_witness_is_not_replaced_by_preserve() {
    if child_handled() {
        return;
    }
    let name = test_name("a_backup_witness_is_not_replaced_by_preserve");
    let dir = super::scratch("backup-witness");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&native, "noop"), "false");
    for part in ["ledger", "head", "seal"] {
        let backup = dir.join(format!("{part}.bak"));
        fs::copy(dir.join(part), &backup).expect(part);
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).expect("mode");
    }
    fs::remove_file(dir.join("seal")).expect("seal");
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let head = fs::read(dir.join("head")).expect("head");
    let preserved = super::fact(&super::spawn_env(
        &dir,
        "preserve",
        &name,
        &[("SIM_WORLD_NATIVE_EXIT_BEFORE_SEAL", "1")],
    ));
    assert_eq!(super::value(&preserved, "reason"), "native-unretained");
    assert_ne!(super::value(&preserved, "invokes"), "0");
    assert_eq!(fs::read(dir.join("head")).expect("head"), head);
    assert!(!dir.join("seal").exists(), "preserve published a seal");
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&again, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_second_seal_sync_failure_keeps_done() {
    if child_handled() {
        return;
    }
    let name = test_name("a_second_seal_sync_failure_keeps_done");
    let dir = super::scratch("second-seal");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    let repair = dir.join("repair-deliver-native");
    assert!(fs::read(&repair).expect("done").starts_with(b"done "));
    assert_eq!(staged_names(&dir).len(), 1);
    let retried = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_SECOND_SEAL", "1")],
    ));
    assert_ne!(super::value(&retried, "noop"), "true");
    assert!(fs::read(&repair).expect("kept").starts_with(b"done "));
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_minted_lock_names_the_new_generation() {
    if child_handled() {
        return;
    }
    let name = test_name("a_minted_lock_names_the_new_generation");
    let dir = super::scratch("minted-name");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    let staged = staged_payloads(&dir);
    assert_eq!(staged.len(), 1);
    let lock = dir.join(".lock");
    fs::write(&lock, b"damaged\n").expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("mode");
    let minted = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&minted, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&minted, "noop"), "false");
    assert_ne!(staged_payloads(&dir), staged);
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_swapped_mint_does_not_publish() {
    if child_handled() {
        return;
    }
    let name = test_name("a_swapped_mint_does_not_publish");
    let dir = super::scratch("swapped-mint");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let lock = dir.join(".lock");
    fs::write(&lock, b"damaged\n").expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("mode");
    let refused = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_SWAP_MINTED_ID", "1")],
    ));
    assert_eq!(super::value(&refused, "tag"), "world/deliver-gap-v1");
    assert_eq!(super::value(&refused, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&fixed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_backup_retry_keeps_the_cold_reader() {
    if child_handled() {
        return;
    }
    let name = test_name("a_backup_retry_keeps_the_cold_reader");
    let dir = super::scratch("backup-retry");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    for part in ["ledger", "head", "seal"] {
        let backup = dir.join(format!("{part}.bak"));
        fs::copy(dir.join(part), &backup).expect(part);
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).expect("mode");
    }
    fs::remove_file(dir.join("seal")).expect("seal");
    let fixed = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let head = fs::read(dir.join("head")).expect("head");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let saved = fs::read(dir.join("head.bak")).expect("head.bak");
    let repair = dir.join("repair-deliver-native");
    let settled = fs::read(&repair).expect("settled receipt");
    assert!(settled.starts_with(b"done "));
    let retried = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_EXIT_BEFORE_OPEN", "1")],
    ));
    assert_eq!(super::value(&retried, "tag"), "world/deliver-v1");
    assert_eq!(super::value(&retried, "reason"), "-");
    assert_eq!(fs::read(&repair).expect("settled receipt"), settled);
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    assert!(!dir.join("seal").exists(), "retry published a seal");
    assert_eq!(fs::read(dir.join("head")).expect("head"), head);
    assert_eq!(fs::read(dir.join("head.bak")).expect("head.bak"), saved);
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&again, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_backup_receipt_miss_keeps_the_prior_commit() {
    if child_handled() {
        return;
    }
    let name = test_name("a_backup_receipt_miss_keeps_the_prior_commit");
    let dir = super::scratch("backup-receipt");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    for part in ["ledger", "head", "seal"] {
        let backup = dir.join(format!("{part}.bak"));
        fs::copy(dir.join(part), &backup).expect(part);
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).expect("mode");
    }
    fs::remove_file(dir.join("seal")).expect("seal");
    let ready = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&ready, "noop"), "true");
    let head = fs::read(dir.join("head")).expect("head");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let saved = fs::read(dir.join("head.bak")).expect("head.bak");
    let repair = dir.join("repair-deliver-native");
    let settled = fs::read(&repair).expect("settled receipt");
    assert!(settled.starts_with(b"done "));
    let missed = super::fact(&super::spawn_env(
        &dir,
        "native",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_BACKUP_RECEIPT", "1")],
    ));
    let body = fs::read(&repair).unwrap_or_default();
    assert_eq!(body, settled);
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    assert!(!dir.join("seal").exists(), "retry published a seal");
    assert_eq!(fs::read(dir.join("head")).expect("head"), head);
    assert_eq!(fs::read(dir.join("head.bak")).expect("head.bak"), saved);
    assert_ne!(super::value(&missed, "noop"), "true");
    let again = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&again, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_later_snapshot_miss_is_not_zero_work() {
    if child_handled() {
        return;
    }
    let name = test_name("a_later_snapshot_miss_is_not_zero_work");
    let dir = super::scratch("later-snapshot");
    let preserved = super::fact(&super::spawn(&dir, "preserve", &name));
    assert_eq!(super::value(&preserved, "tag"), "world/converge-v1");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    assert_eq!(staged_names(&dir).len(), 1);
    rewrite_lock_generation(&dir);
    retarget_primary(&dir);
    let cold = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&cold, "noop"), "true");
    let missed = super::fact(&super::spawn_env(
        &dir,
        "fixed",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_LATER_SNAPSHOT", "1")],
    ));
    assert_ne!(super::value(&missed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_bound_stat_miss_is_not_zero_work() {
    if child_handled() {
        return;
    }
    let name = test_name("a_bound_stat_miss_is_not_zero_work");
    let dir = super::scratch("bound-stat");
    let native = super::fact(&super::spawn(&dir, "native", &name));
    assert_eq!(super::value(&native, "noop"), "false");
    let ready = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_eq!(super::value(&ready, "noop"), "true");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    plant_unverified_binding(&dir);
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    let cold = super::fact(&super::spawn(&dir, "fixed", &name));
    assert_ne!(super::value(&cold, "noop"), "true");
    let missed = super::fact(&super::spawn_env(
        &dir,
        "fixed",
        &name,
        &[("SIM_WORLD_NATIVE_FAIL_BOUND_STAT", "1")],
    ));
    assert_ne!(super::value(&missed, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn child_handled() -> bool {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            true
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            true
        }
        Some("preserve") => {
            super::print_record(&crate::converge::run("preserve").expect("preserve"));
            true
        }
        Some("admit") => {
            super::print_record(&crate::recover::run("admit").expect("admit"));
            true
        }
        Some(other) => panic!("unexpected child {other}"),
        None => false,
    }
}

fn plant_unverified_binding(root: &Path) {
    use sim_kernel::Symbol;
    use sim_lib_journal::{JournalEntry, JournalObject};

    // Plant the invalid binding at the journal boundary. The World publisher
    // itself verifies the staged generation before it can switch the head.
    let journal = crate::converge::caller_journal::open(&root.join("caller/deliver/native"))
        .expect("journal");
    let previous = journal.head().expect("read head").expect("plain head");
    let lease = journal.acquire_lease().expect("lease");
    let object = JournalObject::from_bytes(
        b"deliver/native\n.n.9.9\nabababababababababababababababababababababababababababababababab",
    );
    let entry = JournalEntry::new(
        previous.sequence + 1,
        Some(previous.entry.clone()),
        Symbol::qualified("world", "caller"),
        vec![object.id.clone()],
    );
    journal
        .publish(&lease, Some(&previous), vec![object], vec![entry])
        .expect("plant the unverified binding");
}

fn test_name(name: &str) -> String {
    format!("converge::native_store::tests::reject_tests::{name}")
}

fn rewrite_lock_generation(dir: &Path) {
    let path = dir.join(".lock");
    let before = fs::metadata(&path).expect("lock");
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .expect("open");
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).expect("read");
    let mut next = vec![b'a'; 64];
    next.push(b'\n');
    if bytes == next {
        next = vec![b'b'; 64];
        next.push(b'\n');
    }
    file.seek(SeekFrom::Start(0)).expect("seek");
    file.set_len(0).expect("truncate");
    file.write_all(&next).expect("write");
    file.sync_all().expect("sync");
    let after = fs::metadata(&path).expect("after");
    assert_eq!(before.ino(), after.ino());
}

fn directory_names(dir: &Path) -> Vec<String> {
    let mut names = fs::read_dir(dir)
        .expect("directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn staged_names(dir: &Path) -> Vec<String> {
    let mut names = fs::read_dir(dir)
        .expect("store")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".n."))
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn staged_payloads(dir: &Path) -> Vec<(String, Vec<u8>)> {
    staged_names(dir)
        .into_iter()
        .map(|name| {
            let bytes = fs::read(dir.join(&name)).expect("staged");
            (name, bytes)
        })
        .collect()
}

fn retarget_primary(dir: &Path) {
    let generation = fs::read_to_string(dir.join(".lock")).expect("lock");
    let generation = generation.trim_end();
    assert_eq!(generation.len(), 64);
    let mut out = String::new();
    for line in fs::read_to_string(dir.join("ledger"))
        .expect("ledger")
        .lines()
    {
        if let Some(rest) = line.strip_prefix("lock ") {
            let mut parts = rest.split(' ');
            let dev = parts.next().expect("dev");
            let ino = parts.next().expect("ino");
            assert!(parts.next().is_some());
            assert!(parts.next().is_none());
            out.push_str(&format!("lock {dev} {ino} {generation}\n"));
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    let ledger = dir.join("ledger");
    fs::write(&ledger, &out).expect("ledger");
    fs::set_permissions(&ledger, fs::Permissions::from_mode(0o600)).expect("mode");
    let receipt = format!("sha256 {}\n", super::super::head::digest_of(out.as_bytes()));
    for name in ["head", "seal"] {
        let path = dir.join(name);
        fs::write(&path, &receipt).expect(name);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).expect("mode");
    }
}

fn snapshot(dir: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    (
        fs::read(dir.join("ledger")).unwrap_or_default(),
        fs::read(dir.join("head")).unwrap_or_default(),
        fs::read(dir.join("seal")).unwrap_or_default(),
    )
}
