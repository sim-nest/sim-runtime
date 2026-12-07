// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#[test]
fn a_rival_change_head_is_not_zero_work() {
    if let Ok(role) = std::env::var("SIM_WORLD_NATIVE_CHILD") {
        match role.as_str() {
            "native" | "native-fixed" => {
                show_deliver(
                    &crate::deliver::command(std::slice::from_ref(&role)).expect("deliver"),
                );
            }
            "preserve" => {
                let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").expect("change");
                show(&crate::converge::command(&[role, change]).expect("converge"));
            }
            other => panic!("unexpected child {other}"),
        }
        return;
    }
    let root = scratch("rival-change");
    let name = "converge::caller_journal::tests::a_rival_change_head_is_not_zero_work";
    let native = fact(&spawn(&root, "native", name));
    assert_eq!(value(&native, "tag"), "world/deliver-v1");
    assert_eq!(value(&native, "noop"), "false");
    plant_rival(&root);
    assert_eq!(
        entry_count(&root, "converge", "preserve", Some(CHANGE_A)),
        1
    );
    let first = fact(&spawn_change(&root, "preserve", CHANGE_A, name));
    assert_eq!(value(&first, "reason"), "native-unretained");
    assert_ne!(value(&first, "invokes"), "0");
    assert_eq!(
        entry_count(&root, "converge", "preserve", Some(CHANGE_A)),
        1
    );
    let second = fact(&spawn_change(&root, "preserve", CHANGE_A, name));
    assert_eq!(value(&second, "reason"), "native-unretained");
    assert_ne!(value(&second, "invokes"), "0");
    assert_eq!(
        entry_count(&root, "converge", "preserve", Some(CHANGE_A)),
        1
    );
    let _ = fs::remove_dir_all(root);
}

fn plant_rival(root: &std::path::Path) {
    let dir = operation_dir(root, "converge", "preserve", Some(CHANGE_A));
    let journal = open(&dir).expect("journal");
    let lease = journal.acquire_lease().expect("lease");
    let object = JournalObject::from_bytes(b"rival-payload");
    let entry = JournalEntry::new(
        0,
        None,
        Symbol::qualified("world", "caller"),
        vec![object.id.clone()],
    );
    journal
        .publish(&lease, None, vec![object], vec![entry])
        .expect("rival");
    for path in dir.ancestors().take(5) {
        if path == root {
            break;
        }
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("mode");
    }
}
