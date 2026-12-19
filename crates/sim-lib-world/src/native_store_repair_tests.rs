// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

#[test]
fn a_repair_commit_decides_fresh_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::repair::a_repair_commit_decides_fresh_zero_work";
    marker_repair(name);
    seal_gap(
        name,
        "unreadable-seal",
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_UNLINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_STAT", "1"),
        ],
        true,
    );
    seal_gap(
        name,
        "unsynced-seal",
        &[
            ("SIM_WORLD_NATIVE_FAIL_SEAL_DIR_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SEAL_UNLINK", "1"),
            ("SIM_WORLD_NATIVE_FAIL_SPOIL_SYNC", "1"),
        ],
        false,
    );
}

fn marker_repair(name: &str) {
    let dir = super::scratch("repair-marker");
    let first = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&first, "noop"), "false");
    let settled = fs::read(repair_file(&dir)).expect("settled receipt");
    assert!(settled.starts_with(b"done "));
    let fixed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fixed, "noop"), "true");
    let again = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&again, "noop"), "false");
    assert_eq!(
        fs::read(repair_file(&dir)).expect("settled receipt"),
        settled
    );
    let journal = tree(&dir.join("caller"));
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let head = fs::read(dir.join("head")).expect("head");
    let seal = fs::read(dir.join("seal")).expect("seal");
    let marker = fs::read(dir.join("deliver-native")).expect("marker");
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let missed = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&missed, "reason"), "native-uncommitted");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SECOND_VIEW_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        fs::read(repair_file(&dir))
            .expect("open")
            .starts_with(b"open "),
        "a failed repair wrote done"
    );
    assert_eq!(fs::read(dir.join("deliver-native")).expect("marker"), b"");
    assert_eq!(fs::read(dir.join("seal")).expect("seal"), seal);
    assert_eq!(tree(&dir.join("caller")), journal);
    let blocked = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::value(&blocked, "reason"),
        "native-uncommitted",
        "an open repair became zero work"
    );
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        fs::read(repair_file(&dir))
            .expect("done")
            .starts_with(b"done "),
        "a successful repair left the attempt open"
    );
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    assert_eq!(fs::read(dir.join("head")).expect("head"), head);
    assert_eq!(fs::read(dir.join("seal")).expect("seal"), seal);
    assert_eq!(
        fs::read(dir.join("deliver-native")).expect("marker"),
        marker
    );
    assert_eq!(tree(&dir.join("caller")), journal);
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn seal_gap(name: &str, label: &str, env: &[(&str, &str)], keep_seal: bool) {
    let dir = super::scratch(label);
    let first = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&first, "noop"), "false", "{label}");
    let journal = tree(&dir.join("caller"));
    fs::remove_file(dir.join("seal")).expect(label);
    let failed = super::fact(&super::spawn_env(&dir, "native", name, env));
    assert_eq!(
        super::value(&failed, "reason"),
        "native-unretained",
        "{label}"
    );
    assert!(
        fs::read(repair_file(&dir))
            .expect(label)
            .starts_with(b"open "),
        "{label}"
    );
    assert_eq!(
        fs::metadata(dir.join("head")).expect(label).len(),
        0,
        "{label}"
    );
    let seal = fs::read(dir.join("seal")).expect(label);
    if keep_seal {
        assert_eq!(seal.len(), 72, "{label}");
        assert!(seal.starts_with(b"sha256 "), "{label}");
    }
    assert_eq!(tree(&dir.join("caller")), journal, "{label}");
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(
        super::value(&later, "reason"),
        "native-uncommitted",
        "{label}"
    );
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn a_failed_repair_identity_is_not_zero_work() {
    match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
        Some("native") => {
            super::print_record(&crate::deliver::catalog("native").expect("delivery"));
            return;
        }
        Some("fixed") => {
            super::print_record(&crate::deliver::catalog("native-fixed").expect("fixed"));
            return;
        }
        Some(other) => panic!("unexpected child {other}"),
        None => {}
    }
    let name = "converge::native_store::tests::repair::a_failed_repair_identity_is_not_zero_work";
    done_sync_gap(name);
    ledger_gap(name);
    head_gap(name);
    journal_gap(name);
    marker_read_gap(name);
    parent_sync_gap(name);
    journal_stat_gap(name);
    mode_gap(name);
    planted_empty_marker(name);
    foreign_marker(name);
    empty_probe_gap(name);
    lost_journal_empty_marker(name);
    generation_gap(name);
    rival_repair_gap(name);
    same_stat_gap(name);
    rival_head_gap(name);
    reopen_gap(name);
}

fn done_sync_gap(name: &str) {
    let dir = super::scratch("repair-done-sync");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let record = fs::read(repair_file(&dir)).expect("record");
    assert!(
        record.starts_with(b"open "),
        "a failed done sync stayed done: {record:?}"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn ledger_gap(name: &str) {
    let dir = super::scratch("repair-ledger");
    deliver(&dir, name);
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let journal = tree(&dir.join("caller"));
    let flipped = flip_publication(&ledger);
    fs::write(dir.join("ledger"), &flipped).expect("flip");
    fs::set_permissions(dir.join("ledger"), fs::Permissions::from_mode(0o600)).expect("mode");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        fs::read(repair_file(&dir))
            .expect("done")
            .starts_with(b"done "),
        "a ledger repair skipped its record"
    );
    assert_ne!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    assert_eq!(tree(&dir.join("caller")), journal);
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn head_gap(name: &str) {
    let dir = super::scratch("repair-head");
    deliver(&dir, name);
    let receipt = fs::read(repair_file(&dir)).expect("settled receipt");
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_REPAIR_HEAD", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(
        fs::read(repair_file(&dir)).expect("settled receipt"),
        receipt,
        "a head read opened a repair"
    );
    assert_eq!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn journal_gap(name: &str) {
    let dir = super::scratch("repair-journal");
    deliver(&dir, name);
    let receipt = fs::read(repair_file(&dir)).expect("settled receipt");
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_JOURNAL_SNAPSHOT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(
        fs::read(repair_file(&dir)).expect("settled receipt"),
        receipt,
        "a snapshot error repaired without a record"
    );
    assert!(
        !dir.join("deliver-native").exists(),
        "the marker was repaired"
    );
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        fs::read(repair_file(&dir))
            .expect("done")
            .starts_with(b"done ")
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn marker_read_gap(name: &str) {
    let dir = super::scratch("repair-marker-read");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_SECOND_MARKER_READ", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        fs::read(repair_file(&dir))
            .expect("open")
            .starts_with(b"open "),
        "a failed marker read closed the repair"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn parent_sync_gap(name: &str) {
    let dir = super::scratch("repair-parent-sync");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_PARENT_SYNC", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        fs::read(repair_file(&dir))
            .expect("open")
            .starts_with(b"open "),
        "a failed journal sync closed the repair"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn journal_stat_gap(name: &str) {
    let dir = super::scratch("repair-journal-stat");
    deliver(&dir, name);
    let receipt = fs::read(repair_file(&dir)).expect("settled receipt");
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_JOURNAL_STAT", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(
        fs::read(repair_file(&dir)).expect("settled receipt"),
        receipt,
        "a journal stat error opened a repair"
    );
    assert!(
        !dir.join("deliver-native").exists(),
        "the marker was repaired"
    );
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        fs::read(repair_file(&dir))
            .expect("done")
            .starts_with(b"done ")
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn mode_gap(name: &str) {
    let dir = super::scratch("repair-mode");
    deliver(&dir, name);
    fs::set_permissions(dir.join("head"), fs::Permissions::from_mode(0o644)).expect("mode");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        fs::read(repair_file(&dir))
            .expect("done")
            .starts_with(b"done "),
        "a nonprivate head skipped its record"
    );
    let mode = fs::metadata(dir.join("head"))
        .expect("head")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn planted_empty_marker(name: &str) {
    let dir = super::scratch("repair-planted-empty");
    deliver(&dir, name);
    let receipt = fs::read(repair_file(&dir)).expect("settled receipt");
    let marker = dir.join("deliver-native");
    fs::write(&marker, b"").expect("empty");
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("kept"), b"");
    assert_eq!(
        fs::read(repair_file(&dir)).expect("settled receipt"),
        receipt,
        "a foreign empty file opened a repair"
    );
    let again = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&again, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("kept"), b"");
    assert_eq!(
        fs::read(repair_file(&dir)).expect("settled receipt"),
        receipt,
        "a second look opened a repair"
    );
    let _ = fs::remove_dir_all(dir);
}

fn foreign_marker(name: &str) {
    let dir = super::scratch("repair-foreign-marker");
    deliver(&dir, name);
    let marker = dir.join("deliver-native");
    let foreign = b"foreign!!\n";
    fs::write(&marker, foreign).expect("foreign");
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("kept"), foreign);
    let again = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&again, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("kept"), foreign);
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn reopen_gap(name: &str) {
    let dir = super::scratch("repair-reopen");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REOPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(
        fs::read(repair_file(&dir))
            .expect("open")
            .starts_with(b"open "),
        "a failed reopen left done"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn empty_probe_gap(name: &str) {
    let dir = super::scratch("repair-empty-probe");
    deliver(&dir, name);
    let receipt = fs::read(repair_file(&dir)).expect("settled receipt");
    let marker = dir.join("deliver-native");
    fs::write(&marker, b"").expect("empty");
    fs::set_permissions(&marker, fs::Permissions::from_mode(0o600)).expect("mode");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_FAIL_EMPTY_PROBE", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("kept"), b"");
    assert_eq!(
        fs::read(repair_file(&dir)).expect("settled receipt"),
        receipt,
        "a read error opened a repair"
    );
    let again = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&again, "reason"), "native-unretained");
    assert_eq!(fs::read(&marker).expect("kept"), b"");
    assert_eq!(
        fs::read(repair_file(&dir)).expect("settled receipt"),
        receipt,
        "the next call removed the marker"
    );
    let _ = fs::remove_dir_all(dir);
}

fn lost_journal_empty_marker(name: &str) {
    let dir = super::scratch("repair-empty-journal");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_SECOND_VIEW_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_MARKER_UNLINK", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(dir.join("deliver-native")).expect("empty"), b"");
    assert!(
        fs::read(repair_file(&dir))
            .expect("open")
            .starts_with(b"open ")
    );
    fs::remove_dir_all(dir.join("caller")).expect("journal");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        fs::read(repair_file(&dir))
            .expect("done")
            .starts_with(b"done ")
    );
    assert_eq!(
        fs::read(dir.join("deliver-native")).expect("marker"),
        b"committed\n"
    );
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn generation_gap(name: &str) {
    let dir = super::scratch("repair-generation");
    deliver(&dir, name);
    let ledger = fs::read(dir.join("ledger")).expect("ledger");
    let lock = dir.join(".lock");
    fs::write(&lock, b"damaged\n").expect("lock");
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).expect("mode");
    let repaired = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&repaired, "noop"), "false");
    assert!(
        fs::read(repair_file(&dir))
            .expect("record")
            .starts_with(b"done "),
        "a generation change replaced receipts with no repair"
    );
    assert_ne!(fs::read(dir.join("ledger")).expect("ledger"), ledger);
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "noop"), "true");
    let _ = fs::remove_dir_all(dir);
}

fn rival_repair_gap(name: &str) {
    let dir = super::scratch("repair-rival");
    deliver(&dir, name);
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[("SIM_WORLD_NATIVE_RIVAL_REPAIR", "1")],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert_eq!(fs::read(repair_file(&dir)).expect("open"), b"open 9\n");
    let fresh = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&fresh, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn rival_head_gap(name: &str) {
    let dir = super::scratch("repair-rival-head");
    plant_rival(&dir);
    let failed = super::fact(&super::spawn(&dir, "native", name));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    assert!(!repair_file(&dir).exists(), "a rival head opened a repair");
    assert!(
        !dir.join("deliver-native").exists(),
        "a rival head wrote a marker"
    );
    assert!(!dir.join("ledger").exists(), "a rival head wrote a ledger");
    assert!(!dir.join("head").exists(), "a rival head wrote a head");
    assert!(!dir.join("seal").exists(), "a rival head wrote a seal");
    let _ = fs::remove_dir_all(dir);
}

fn plant_rival(root: &Path) {
    use std::sync::Arc;

    use sim_kernel::Symbol;
    use sim_lib_journal::{
        BackendCapabilities, HostDirJournalBackend, Journal, JournalEntry, JournalObject,
    };
    use sim_table_fs::UbuntuHostDirPort;

    let dir = root.join("caller/deliver/native");
    let port = UbuntuHostDirPort::open(dir).expect("port");
    let backend = HostDirJournalBackend::open(
        Arc::new(port),
        BackendCapabilities {
            linearizable_cas: true,
            durable_publish: true,
        },
        64,
    )
    .expect("backend");
    let journal = Journal::new(backend);
    let lease = journal.acquire_lease().expect("lease");
    let object = JournalObject::from_bytes(b"rival-head");
    let entry = JournalEntry::new(
        0,
        None,
        Symbol::qualified("world", "caller"),
        vec![object.id.clone()],
    );
    journal
        .publish(&lease, None, vec![object], vec![entry])
        .expect("rival");
}

fn same_stat_gap(name: &str) {
    let dir = super::scratch("repair-same-stat");
    deliver(&dir, name);
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::fact(&super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_SAME_STAT", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REOPEN", "1"),
        ],
    ));
    assert_eq!(super::value(&failed, "reason"), "native-unretained");
    let record = fs::read(repair_file(&dir)).expect("record");
    assert!(
        record.starts_with(b"open "),
        "a failed identity check left done: {record:?}"
    );
    let later = super::fact(&super::spawn(&dir, "fixed", name));
    assert_eq!(super::value(&later, "reason"), "native-uncommitted");
    let _ = fs::remove_dir_all(dir);
}

fn deliver(dir: &Path, name: &str) {
    let first = super::fact(&super::spawn(dir, "native", name));
    assert_eq!(super::value(&first, "noop"), "false");
    assert!(
        fs::read(repair_file(dir))
            .expect("settled receipt")
            .starts_with(b"done ")
    );
}

fn flip_publication(bytes: &[u8]) -> Vec<u8> {
    let mut owned = bytes.to_vec();
    let pos = owned
        .windows(4)
        .position(|window| window == b"pub ")
        .expect("publication");
    let index = pos + 4;
    owned[index] = if owned[index] == b'a' { b'b' } else { b'a' };
    owned
}

fn repair_file(dir: &Path) -> std::path::PathBuf {
    dir.join("repair-deliver-native")
}

fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let mut paths: Vec<_> = fs::read_dir(dir)
        .expect("dir")
        .map(|entry| entry.expect("entry").path())
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            walk(root, &path, out);
        } else {
            let name = path
                .strip_prefix(root)
                .expect("prefix")
                .to_string_lossy()
                .into_owned();
            out.push((name, fs::read(&path).expect("file")));
        }
    }
}
