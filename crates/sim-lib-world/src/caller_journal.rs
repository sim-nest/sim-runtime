// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One journal commit for one World operation.
//!
//! The operation is the law plus the selected change when the caller
//! supplies one. Two changes of one law do not share a head. A fresh
//! process reports an operation only when the journal head names it. A
//! failed publish leaves the earlier head in place. A later attempt reads
//! that head before it publishes again.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sim_lib_journal::{BackendCapabilities, HostDirJournalBackend, Journal};
use sim_table_fs::UbuntuHostDirPort;

const BOUND: usize = 64;

enum Bind {
    Memory,
    Directory(PathBuf),
    Unavailable,
}

/// Reports whether this operation's journal head is already committed.
pub(crate) fn owns(kind: &str, case: &str, change: Option<&str>) -> bool {
    let Bind::Directory(root) = bind() else {
        return false;
    };
    owns_in(&root, kind, case, change)
}

/// Publishes this operation, or keeps the head when it is already committed.
///
/// A missing native directory in a test is process memory and publishes
/// nothing. A production process with no home directory does not report a
/// commit. When publication returns an error, success requires the head to
/// name the exact intended generation and digest. A previous identity is
/// not that commit. A lost acknowledgement after the head switches still
/// counts. A refusal before the switch does not. A change id selects a
/// different commit from the same law with another change, and from the
/// law with no change.
pub(crate) fn publish(kind: &str, case: &str, change: Option<&str>) -> bool {
    if !operation_name(kind, case, change) {
        return false;
    }
    // A change publication did not prepare the previous attempt's open id.
    if change.is_some() {
        bind::note_open_repair(None);
    }
    match bind() {
        Bind::Memory => true,
        Bind::Unavailable => false,
        Bind::Directory(root) => publish_in(&root, kind, case, change),
    }
}

fn owns_in(root: &Path, kind: &str, case: &str, change: Option<&str>) -> bool {
    if !operation_name(kind, case, change) {
        return false;
    }
    if super::native_store::open_state(root, false).is_none() {
        return false;
    }
    let dir = operation_dir(root, kind, case, change);
    dir.is_dir() && open(&dir).is_some_and(|journal| one_match(&journal, kind, case, change))
}

fn publish_in(root: &Path, kind: &str, case: &str, change: Option<&str>) -> bool {
    if !super::native_store::ensure_private_root(root) {
        return false;
    }
    #[cfg(test)]
    if std::env::var_os("SIM_WORLD_NATIVE_WIDEN_AFTER_ENSURE").is_some() {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o755));
    }
    let dir = operation_dir(root, kind, case, change);
    #[cfg(test)]
    bind::drop_owned_journal(&dir);
    bind::clear_observed_mismatch();
    if owns_in(root, kind, case, change)
        && bind::staged_already_named(kind, case)
        && bind::note_verified_current(root, kind, case)
    {
        return true;
    }
    if super::native_store::open_state(root, false).is_none() {
        return false;
    }
    let Some(journal) = open(&dir) else {
        return false;
    };
    let intended = bind::intended_payload(kind, case, change);
    match bind::commit_payload(&journal, root, kind, case, change, &intended) {
        bind::Attempt::Published => true,
        bind::Attempt::LostAcknowledgement => {
            open(&dir).is_some_and(|seen| bind::head_matches(&seen, &intended))
        }
        bind::Attempt::MissingHead => {
            bind::append_missing(&dir, root, kind, case, change, &intended)
        }
        bind::Attempt::Refused => false,
    }
}

fn one_match(
    journal: &Journal<HostDirJournalBackend>,
    kind: &str,
    case: &str,
    change: Option<&str>,
) -> bool {
    bind::names(journal, kind, case, change)
}

fn identity(kind: &str, case: &str, change: Option<&str>) -> Vec<u8> {
    match change {
        Some(id) => format!("{kind}/{case}/{id}").into_bytes(),
        None => format!("{kind}/{case}").into_bytes(),
    }
}

#[cfg(test)]
fn entry_count(root: &Path, kind: &str, case: &str, change: Option<&str>) -> usize {
    let dir = operation_dir(root, kind, case, change);
    open(&dir)
        .and_then(|journal| journal.verified_snapshot().ok())
        .map(|snapshot| snapshot.entries().len())
        .unwrap_or(0)
}

pub(super) fn open(dir: &Path) -> Option<Journal<HostDirJournalBackend>> {
    let port = UbuntuHostDirPort::open(dir.to_path_buf()).ok()?;
    let backend = HostDirJournalBackend::open(
        Arc::new(port),
        BackendCapabilities {
            linearizable_cas: true,
            durable_publish: true,
        },
        BOUND,
    )
    .ok()?;
    Some(Journal::new(backend))
}

fn operation_dir(root: &Path, kind: &str, case: &str, change: Option<&str>) -> PathBuf {
    let mut path = root.join("caller").join(kind).join(case);
    if let Some(id) = change {
        path.push(id);
    }
    path
}

fn operation_name(kind: &str, case: &str, change: Option<&str>) -> bool {
    named(kind, case) && change.is_none_or(change_id)
}

/// Reports whether `value` can name one selected change.
pub(crate) fn change_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn bind() -> Bind {
    if let Some(value) = std::env::var_os("SIM_WORLD_NATIVE_DIR").filter(|value| !value.is_empty())
    {
        return Bind::Directory(PathBuf::from(value));
    }
    if cfg!(test) {
        return Bind::Memory;
    }
    match std::env::var_os("HOME") {
        Some(value) if !value.is_empty() => {
            let mut path = PathBuf::from(value);
            path.extend([".local", "state", "sim", "world-native"]);
            Bind::Directory(path)
        }
        _ => Bind::Unavailable,
    }
}

fn named(kind: &str, case: &str) -> bool {
    [kind, case].into_iter().all(|value| {
        let mut bytes = value.bytes();
        matches!(bytes.next(), Some(b'a'..=b'z'))
            && value.len() <= 32
            && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    })
}

#[path = "caller_journal_bind.rs"]
mod bind;
pub(crate) use bind::{
    Bound, binding, bound_in, clear_published, clear_staged, note_open_repair,
    published_is_current, remember,
};

#[path = "caller_journal_claim.rs"]
mod journal_claim;
pub(crate) use journal_claim::{
    JournalState, clear_carried_owned, journal_state, note_owned_journal,
};

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use sim_kernel::{Datum, Symbol};
    use sim_lib_journal::{JournalEntry, JournalError, JournalObject};

    use super::{
        change_id, entry_count, named, one_match, open, operation_dir, owns_in, publish_in,
    };

    #[test]
    fn a_retry_reads_the_original_and_a_rival_does_not_replace_it() {
        let root = scratch("retry");
        assert!(publish_in(&root, "converge", "preserve", None));
        assert_eq!(entry_count(&root, "converge", "preserve", None), 1);
        assert!(publish_in(&root, "converge", "preserve", None));
        assert_eq!(entry_count(&root, "converge", "preserve", None), 1);
        assert!(owns_in(&root, "converge", "preserve", None));
        assert!(!owns_in(&root, "converge", "honest", None));

        let dir = operation_dir(&root, "converge", "preserve", None);
        let journal = open(&dir).expect("journal");
        let lease = journal.acquire_lease().expect("lease");
        let object = JournalObject::from_bytes(b"converge/honest");
        let entry = JournalEntry::new(
            0,
            None,
            Symbol::qualified("world", "caller"),
            vec![object.id.clone()],
        );
        let refused = journal.publish(&lease, None, vec![object], vec![entry]);
        assert!(matches!(refused, Err(JournalError::ConflictingDelivery)));
        let reopened = open(&dir).expect("reopen");
        assert!(one_match(&reopened, "converge", "preserve", None));
        assert_eq!(entry_count(&root, "converge", "preserve", None), 1);
        assert!(publish_in(&root, "converge", "honest", None));
        assert!(owns_in(&root, "converge", "honest", None));
        assert!(owns_in(&root, "converge", "preserve", None));
        assert!(named("converge", "preserve"));
        assert!(!named("converge", "../preserve"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_fresh_process_accepts_only_the_matching_commit() {
        match std::env::var("SIM_WORLD_NATIVE_CHILD").ok().as_deref() {
            Some("preserve" | "honest" | "parallel") => {
                let case = std::env::var("SIM_WORLD_NATIVE_CHILD").expect("child");
                show(&crate::converge::run(&case).expect("case"));
                return;
            }
            Some("native") => {
                show(&crate::converge::run("native").expect("native"));
                return;
            }
            Some(other) => panic!("unexpected child {other}"),
            None => {}
        }
        let root = scratch("fresh");
        let name =
            "converge::caller_journal::tests::a_fresh_process_accepts_only_the_matching_commit";
        let first = fact(&spawn(&root, "preserve", name));
        assert_eq!(value(&first, "tag"), "world/converge-v1");
        assert_eq!(value(&first, "case"), "preserve");
        assert_ne!(value(&first, "invokes"), "0");
        assert_eq!(entry_count(&root, "converge", "preserve", None), 1);
        let matched = fact(&spawn(&root, "preserve", name));
        assert_eq!(value(&matched, "tag"), "world/converge-v1");
        assert_eq!(value(&matched, "case"), "preserve");
        assert_eq!(value(&matched, "invokes"), "0");
        assert_eq!(value(&matched, "effects"), "0");
        assert_eq!(entry_count(&root, "converge", "preserve", None), 1);
        let other = fact(&spawn(&root, "honest", name));
        assert_eq!(value(&other, "tag"), "world/converge-v1");
        assert_eq!(value(&other, "case"), "honest");
        assert_ne!(value(&other, "invokes"), "0");
        let native = fact(&spawn(&root, "native", name));
        assert_eq!(value(&native, "tag"), "world/converge-gap-v1");
        assert_eq!(value(&native, "reason"), "native-uncommitted");
        let failed = fact(&spawn_env(
            &root,
            "parallel",
            name,
            &[("SIM_WORLD_NATIVE_FAIL_SYNC", "1")],
        ));
        assert_eq!(value(&failed, "reason"), "native-unretained");
        let kept = fact(&spawn(&root, "preserve", name));
        assert_eq!(value(&kept, "case"), "preserve");
        assert_eq!(value(&kept, "invokes"), "0");
        assert_eq!(entry_count(&root, "converge", "preserve", None), 1);
        assert!(!operation_dir(&root, "converge", "parallel", None).exists());
        let _ = fs::remove_dir_all(root);
    }

    const CHANGE_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const CHANGE_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn a_different_change_is_a_different_commit() {
        if let Ok(case) = std::env::var("SIM_WORLD_NATIVE_CHILD") {
            let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").ok();
            let mut args = vec![case];
            if let Some(id) = change {
                args.push(id);
            }
            show(&crate::converge::command(&args).expect("converge"));
            return;
        }
        assert!(change_id(CHANGE_A));
        assert!(!change_id("not-a-change"));
        assert!(!named("converge", CHANGE_A));
        let root = scratch("change");
        let name = "converge::caller_journal::tests::a_different_change_is_a_different_commit";
        let first = fact(&spawn_change(&root, "preserve", CHANGE_A, name));
        assert_eq!(value(&first, "tag"), "world/converge-v1");
        assert_ne!(value(&first, "invokes"), "0");
        assert_eq!(
            entry_count(&root, "converge", "preserve", Some(CHANGE_A)),
            1
        );
        assert_eq!(entry_count(&root, "converge", "preserve", None), 0);
        let matched = fact(&spawn_change(&root, "preserve", CHANGE_A, name));
        assert_eq!(value(&matched, "invokes"), "0");
        assert_eq!(value(&matched, "effects"), "0");
        assert_eq!(
            entry_count(&root, "converge", "preserve", Some(CHANGE_A)),
            1
        );
        let other = fact(&spawn_change(&root, "preserve", CHANGE_B, name));
        assert_eq!(value(&other, "case"), "preserve");
        assert_ne!(value(&other, "invokes"), "0");
        assert_eq!(
            entry_count(&root, "converge", "preserve", Some(CHANGE_B)),
            1
        );
        assert_eq!(
            entry_count(&root, "converge", "preserve", Some(CHANGE_A)),
            1
        );
        let bare = fact(&spawn(&root, "preserve", name));
        assert_ne!(value(&bare, "invokes"), "0");
        assert_eq!(entry_count(&root, "converge", "preserve", None), 1);
        let honest = fact(&spawn_change(&root, "honest", CHANGE_A, name));
        assert_eq!(value(&honest, "case"), "honest");
        assert_ne!(value(&honest, "invokes"), "0");
        let native = fact(&spawn_change(&root, "native", CHANGE_A, name));
        assert_eq!(value(&native, "tag"), "world/converge-gap-v1");
        assert_eq!(value(&native, "reason"), "native-uncommitted");
        assert!(!operation_dir(&root, "converge", "native", Some(CHANGE_A)).exists());
        let again = fact(&spawn_change(&root, "preserve", CHANGE_A, name));
        assert_eq!(value(&again, "invokes"), "0");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_delivery_change_binds_the_writer_and_the_reader() {
        if let Ok(realization) = std::env::var("SIM_WORLD_NATIVE_CHILD") {
            let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").expect("change");
            show_deliver(&crate::deliver::command(&[realization, change]).expect("deliver"));
            return;
        }
        let root = scratch("deliver-change");
        let name =
            "converge::caller_journal::tests::a_delivery_change_binds_the_writer_and_the_reader";
        let native = fact(&spawn_change(&root, "native", CHANGE_A, name));
        assert_eq!(value(&native, "tag"), "world/deliver-v1");
        assert_eq!(value(&native, "noop"), "false");
        assert_eq!(entry_count(&root, "deliver", "native", Some(CHANGE_A)), 1);
        let other = fact(&spawn_change(&root, "native-fixed", CHANGE_B, name));
        assert_eq!(value(&other, "tag"), "world/deliver-gap-v1");
        assert_eq!(value(&other, "reason"), "native-uncommitted");
        let fixed = fact(&spawn_change(&root, "native-fixed", CHANGE_A, name));
        assert_eq!(value(&fixed, "tag"), "world/deliver-v1");
        assert_eq!(value(&fixed, "noop"), "true");
        assert_eq!(value(&fixed, "realization"), "native");
        let model = fact(&spawn_change(&root, "model", CHANGE_A, name));
        assert_eq!(value(&model, "noop"), "false");
        assert_eq!(entry_count(&root, "deliver", "model", Some(CHANGE_A)), 1);
        let model_again = fact(&spawn_change(&root, "model", CHANGE_A, name));
        assert_eq!(value(&model_again, "noop"), "true");
        assert_eq!(entry_count(&root, "deliver", "model", Some(CHANGE_A)), 1);
        let model_other = fact(&spawn_change(&root, "model", CHANGE_B, name));
        assert_eq!(value(&model_other, "noop"), "false");
        assert_eq!(entry_count(&root, "deliver", "model", Some(CHANGE_B)), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_scoped_delivery_does_not_publish_the_law_only_journal() {
        if let Ok(realization) = std::env::var("SIM_WORLD_NATIVE_CHILD") {
            let record = match std::env::var("SIM_WORLD_NATIVE_CHANGE") {
                Ok(change) => crate::deliver::command(&[realization, change]).expect("deliver"),
                Err(_) => {
                    crate::deliver::command(std::slice::from_ref(&realization)).expect("deliver")
                }
            };
            show_deliver(&record);
            return;
        }
        let root = scratch("scoped-alias");
        let name = "converge::caller_journal::tests::a_scoped_delivery_does_not_publish_the_law_only_journal";
        let before = fact(&spawn(&root, "native-fixed", name));
        assert_eq!(value(&before, "tag"), "world/deliver-gap-v1");
        assert_eq!(value(&before, "reason"), "native-uncommitted");
        let wrote = fact(&spawn_change(&root, "native", CHANGE_A, name));
        assert_eq!(value(&wrote, "tag"), "world/deliver-v1");
        assert_eq!(value(&wrote, "noop"), "false");
        assert_eq!(entry_count(&root, "deliver", "native", Some(CHANGE_A)), 1);
        assert_eq!(entry_count(&root, "deliver", "native", None), 0);
        let same = fact(&spawn_change(&root, "native-fixed", CHANGE_A, name));
        assert_eq!(value(&same, "noop"), "true");
        let other = fact(&spawn_change(&root, "native-fixed", CHANGE_B, name));
        assert_eq!(value(&other, "tag"), "world/deliver-gap-v1");
        assert_eq!(value(&other, "reason"), "native-uncommitted");
        let unscoped = fact(&spawn(&root, "native-fixed", name));
        assert_eq!(value(&unscoped, "tag"), "world/deliver-gap-v1");
        assert_eq!(value(&unscoped, "reason"), "native-uncommitted");
        assert_eq!(entry_count(&root, "deliver", "native", None), 0);
        let bare = scratch("unscoped-positive");
        let writer = fact(&spawn(&bare, "native", name));
        assert_eq!(value(&writer, "tag"), "world/deliver-v1");
        assert_eq!(value(&writer, "noop"), "false");
        assert_eq!(entry_count(&bare, "deliver", "native", None), 1);
        let fixed = fact(&spawn(&bare, "native-fixed", name));
        assert_eq!(value(&fixed, "noop"), "true");
        let _ = fs::remove_dir_all(root);
        let _ = fs::remove_dir_all(bare);
    }

    #[test]
    fn a_named_command_creates_a_private_root_under_umask_022() {
        if let Ok(role) = std::env::var("SIM_WORLD_NATIVE_CHILD") {
            let _ = rustix::process::umask(rustix::fs::Mode::from_raw_mode(0o022));
            let record = match role.as_str() {
                "commit-b" => crate::deliver::command(&["native".to_owned(), CHANGE_B.to_owned()]),
                "commit-a" => crate::deliver::command(&["native".to_owned(), CHANGE_A.to_owned()]),
                "read-a" => {
                    crate::deliver::command(&["native-fixed".to_owned(), CHANGE_A.to_owned()])
                }
                "unscoped" | "foreign" => crate::deliver::command(&["native".to_owned()]),
                "unscoped-read" => crate::deliver::command(&["native-fixed".to_owned()]),
                other => panic!("unexpected child {other}"),
            };
            show_deliver(&record.expect("deliver"));
            return;
        }
        let name = "converge::caller_journal::tests::a_named_command_creates_a_private_root_under_umask_022";
        let root = absent_root("umask-022");
        let commit_b = fact(&spawn(&root, "commit-b", name));
        assert_eq!(value(&commit_b, "tag"), "world/deliver-v1");
        assert_eq!(value(&commit_b, "noop"), "false");
        assert_eq!(unix_mode(&root), 0o700);
        assert!(
            !root.join(".lock").exists(),
            "named publication created a lock"
        );
        assert!(!operation_dir(&root, "deliver", "native", Some(CHANGE_A)).exists());
        let read_a = fact(&spawn(&root, "read-a", name));
        assert_eq!(value(&read_a, "reason"), "native-uncommitted");
        assert!(!root.join(".lock").exists(), "a read miss created a lock");
        assert!(!operation_dir(&root, "deliver", "native", Some(CHANGE_A)).exists());
        assert_eq!(unix_mode(&root), 0o700);
        let commit_a = fact(&spawn(&root, "commit-a", name));
        assert_eq!(value(&commit_a, "tag"), "world/deliver-v1");
        assert_eq!(value(&commit_a, "noop"), "false");
        let wrote = fact(&spawn(&root, "unscoped", name));
        assert_eq!(value(&wrote, "tag"), "world/deliver-v1");
        assert_eq!(value(&wrote, "noop"), "false");
        assert!(
            root.join(".lock").is_file(),
            "the unscoped writer left no lock"
        );
        assert!(
            root.join("deliver-native").is_file(),
            "the marker is missing"
        );
        let again = fact(&spawn(&root, "unscoped-read", name));
        assert_eq!(value(&again, "tag"), "world/deliver-v1");
        assert_eq!(value(&again, "noop"), "true");
        let replay = fact(&spawn(&root, "read-a", name));
        assert_eq!(value(&replay, "tag"), "world/deliver-v1");
        assert_eq!(value(&replay, "noop"), "true");
        let _ = fs::remove_dir_all(root.parent().expect("parent"));

        let foreign = scratch("foreign-root").join("world-native");
        fs::create_dir(&foreign).expect("foreign");
        fs::set_permissions(&foreign, fs::Permissions::from_mode(0o755)).expect("mode");
        let refused = fact(&spawn(&foreign, "foreign", name));
        assert_eq!(value(&refused, "reason"), "native-unretained");
        assert_eq!(unix_mode(&foreign), 0o755);
        let named = fact(&spawn(&foreign, "commit-b", name));
        assert_eq!(value(&named, "reason"), "native-unretained");
        assert_eq!(unix_mode(&foreign), 0o755);
        assert!(
            !foreign.join(".lock").exists(),
            "a foreign root gained a lock"
        );
        let _ = fs::remove_dir_all(foreign.parent().expect("parent"));

        let missing = scratch("read-miss").join("world-native");
        let miss = fact(&spawn(&missing, "read-a", name));
        assert_eq!(value(&miss, "reason"), "native-uncommitted");
        assert!(!missing.exists(), "a read miss created the root");
        let _ = fs::remove_dir_all(missing.parent().expect("parent"));
    }

    #[test]
    fn a_widened_root_is_not_a_retained_commit() {
        if let Ok(role) = std::env::var("SIM_WORLD_NATIVE_CHILD") {
            let record = match role.as_str() {
                "commit" | "retry" => {
                    crate::deliver::command(&["native".to_owned(), CHANGE_A.to_owned()])
                }
                "read" => {
                    crate::deliver::command(&["native-fixed".to_owned(), CHANGE_A.to_owned()])
                }
                other => panic!("unexpected child {other}"),
            };
            show_deliver(&record.expect("deliver"));
            return;
        }
        let name = "converge::caller_journal::tests::a_widened_root_is_not_a_retained_commit";
        let root = absent_root("widened");
        let wrote = fact(&spawn(&root, "commit", name));
        assert_eq!(value(&wrote, "tag"), "world/deliver-v1");
        assert_eq!(value(&wrote, "noop"), "false");
        assert_eq!(unix_mode(&root), 0o700);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).expect("mode");
        let read = fact(&spawn(&root, "read", name));
        assert_ne!(value(&read, "noop"), "true");
        assert_eq!(value(&read, "reason"), "native-uncommitted");
        assert_eq!(unix_mode(&root), 0o755);
        let retry = fact(&spawn(&root, "retry", name));
        assert_eq!(value(&retry, "reason"), "native-unretained");
        assert_eq!(unix_mode(&root), 0o755);
        assert!(!root.join(".lock").exists(), "a widened root gained a lock");
        let between = absent_root("widen-between");
        let refused = fact(&spawn_env(
            &between,
            "commit",
            name,
            &[("SIM_WORLD_NATIVE_WIDEN_AFTER_ENSURE", "1")],
        ));
        assert_eq!(value(&refused, "reason"), "native-unretained");
        assert_eq!(unix_mode(&between), 0o755);
        assert!(
            !operation_dir(&between, "deliver", "native", Some(CHANGE_A)).exists(),
            "a rejected root published a journal"
        );
        assert!(
            !between.join(".lock").exists(),
            "a rejected root gained a lock"
        );
        let missed = fact(&spawn(&between, "read", name));
        assert_eq!(value(&missed, "reason"), "native-uncommitted");
        assert_eq!(unix_mode(&between), 0o755);
        assert!(
            !operation_dir(&between, "deliver", "native", Some(CHANGE_A)).exists(),
            "the reader published a journal"
        );
        let _ = fs::remove_dir_all(root.parent().expect("parent"));
        let _ = fs::remove_dir_all(between.parent().expect("parent"));
    }

    fn absent_root(name: &str) -> PathBuf {
        scratch(name).join("world-native")
    }

    fn unix_mode(path: &Path) -> u32 {
        fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }

    fn spawn_change(dir: &Path, role: &str, change: &str, test: &str) -> String {
        spawn_env(dir, role, test, &[("SIM_WORLD_NATIVE_CHANGE", change)])
    }

    fn show_deliver(record: &Datum) {
        println!(
            "NATIVE_RESULT tag={} realization={} noop={} reason={}",
            text(record, "tag"),
            text(record, "realization"),
            flag(record, "noop"),
            text(record, "reason")
        );
    }

    fn flag(record: &Datum, name: &str) -> String {
        match field(record, name) {
            Some(Datum::Bool(value)) => value.to_string(),
            _ => "-".to_owned(),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sim-world-caller-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("scratch");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
        dir
    }

    fn spawn(dir: &Path, role: &str, test: &str) -> String {
        spawn_env(dir, role, test, &[])
    }

    fn spawn_env(dir: &Path, role: &str, test: &str, extra: &[(&str, &str)]) -> String {
        let mut command = Command::new(std::env::current_exe().expect("test executable"));
        command
            .args(["--exact", test, "--nocapture", "--test-threads=1"])
            .env("SIM_WORLD_NATIVE_CHILD", role)
            .env("SIM_WORLD_NATIVE_DIR", dir)
            .stdin(Stdio::null());
        for (key, value) in extra {
            command.env(key, value);
        }
        let output = command.output().expect("later process");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(
            output.status.success(),
            "later process failed\n{stdout}\n{stderr}"
        );
        stdout
    }

    fn fact(stdout: &str) -> String {
        let (_, rest) = stdout
            .split_once("NATIVE_RESULT ")
            .unwrap_or_else(|| panic!("missing native result\n{stdout}"));
        rest.lines().next().unwrap_or(rest).to_owned()
    }

    fn value<'a>(line: &'a str, key: &str) -> &'a str {
        line.split_whitespace()
            .find_map(|field| field.strip_prefix(&format!("{key}=")))
            .unwrap_or_else(|| panic!("missing {key} in {line}"))
    }

    fn show(record: &Datum) {
        println!(
            "NATIVE_RESULT tag={} case={} invokes={} effects={} reason={}",
            text(record, "tag"),
            text(record, "case"),
            number(record, "invokes"),
            number(record, "effects"),
            text(record, "reason")
        );
    }

    fn text(record: &Datum, name: &str) -> String {
        if name == "tag" {
            return match record {
                Datum::Node { tag, .. } => tag.as_qualified_str(),
                _ => "-".to_owned(),
            };
        }
        match field(record, name) {
            Some(Datum::String(value)) => value.clone(),
            _ => "-".to_owned(),
        }
    }

    fn number(record: &Datum, name: &str) -> String {
        match field(record, name) {
            Some(Datum::Number(value)) => value.canonical.clone(),
            _ => "-".to_owned(),
        }
    }

    fn field<'a>(record: &'a Datum, name: &str) -> Option<&'a Datum> {
        let Datum::Node { fields, .. } = record else {
            return None;
        };
        fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == name)
            .map(|(_, value)| value)
    }

    include!("caller_journal_rival_tests.rs");
}
