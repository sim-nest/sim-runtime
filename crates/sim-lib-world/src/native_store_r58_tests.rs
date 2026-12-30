// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A failed repair owes the next worker its history:
//! the retry recovers under the original grant - the
//! open record's id - instead of re-asking a new
//! commission.

use std::fs;

fn repair_record(dir: &std::path::Path) -> String {
    fs::read_to_string(dir.join("repair-deliver-native")).expect("repair record")
}

fn journal_entries(dir: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.join("caller")];
    while let Some(path) = stack.pop() {
        for entry in fs::read_dir(&path).expect("journal dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                stack.push(path);
            } else {
                out.push(
                    path.file_name()
                        .expect("name")
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    out.sort();
    out
}

#[test]
fn failed_repair_is_recovered_under_its_original_grant() {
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
    let name = "converge::native_store::tests::repair_cold::r58::failed_repair_is_recovered_under_its_original_grant";
    let dir = super::super::scratch("r58-failed-repair");
    let first = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(super::super::value(&first, "noop"), "false", "{first}");
    assert!(
        repair_record(&dir).starts_with("done "),
        "{}",
        repair_record(&dir)
    );
    let journal_before = journal_entries(&dir);
    // The repair fails at the done-sync barrier and
    // leaves its grant open.
    fs::remove_file(dir.join("deliver-native")).expect("marker");
    let failed = super::super::fact(&super::super::spawn_env(
        &dir,
        "native",
        name,
        &[
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_DONE_SYNC", "1"),
            ("SIM_WORLD_NATIVE_FAIL_REPAIR_REVERT_CREATE", "1"),
        ],
    ));
    assert_eq!(
        super::super::value(&failed, "reason"),
        "native-unretained",
        "{failed}"
    );
    let open = repair_record(&dir);
    assert!(
        open.starts_with("open "),
        "a failed done sync stayed done: {open:?}"
    );
    let grant = open
        .trim()
        .strip_prefix("open ")
        .expect("grant id")
        .to_owned();
    // The next worker recovers under the original
    // grant: the settled record keeps the open id,
    // and the journal gains no second commission.
    let retry = super::super::fact(&super::super::spawn(&dir, "native", name));
    assert_eq!(super::super::value(&retry, "noop"), "false", "{retry}");
    assert_eq!(repair_record(&dir), format!("done {grant}\n"));
    assert_eq!(journal_entries(&dir), journal_before);
    let _ = fs::remove_dir_all(dir);
}
