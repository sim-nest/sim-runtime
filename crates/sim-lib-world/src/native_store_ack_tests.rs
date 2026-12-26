// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
#[test]
fn writer_acknowledgement_matches_its_next_reader() {
    if child_delivery() {
        return;
    }
    let test = test_name("writer_acknowledgement_matches_its_next_reader");
    // Positive: the writer acknowledges success, resolves
    // its hold, and the next reader matches the publication.
    {
        let dir = super::super::scratch("ack-matches-reader");
        let _ = super::super::fact(&super::super::spawn(&dir, "native", &test));
        fs::remove_file(dir.join("deliver-native")).expect("marker");
        let writer = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_eq!(super::super::value(&writer, "tag"), "world/deliver-v1", "{writer}");
        assert_eq!(super::super::value(&writer, "noop"), "false", "{writer}");
        assert!(
            !dir.join("repair-deliver-native.hold").exists(),
            "the acknowledging writer left its hold"
        );
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
        assert_eq!(super::super::value(&cold, "tag"), "world/deliver-v1", "{cold}");
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        fs::remove_dir_all(dir).expect("scratch");
    }
    // Adverse: the writer acknowledges success, but a hold
    // survives. The next reader must not match the
    // publication: exact adverse reasons, hold preserved.
    {
        let dir = super::super::scratch("ack-with-surviving-hold");
        let _ = super::super::fact(&super::super::spawn(&dir, "native", &test));
        fs::remove_file(dir.join("deliver-native")).expect("marker");
        let writer = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_eq!(super::super::value(&writer, "tag"), "world/deliver-v1", "{writer}");
        assert_eq!(super::super::value(&writer, "noop"), "false", "{writer}");
        fs::write(dir.join("repair-deliver-native.hold"), b"open 2\n").expect("surviving hold");
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
        assert_eq!(
            super::super::value(&cold, "reason"),
            "native-uncommitted",
            "{cold}"
        );
        assert_eq!(super::super::value(&cold, "noop"), "-", "{cold}");
        let next = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_eq!(
            super::super::value(&next, "reason"),
            "native-unretained",
            "{next}"
        );
        assert_eq!(
            fs::read(dir.join("repair-deliver-native.hold")).expect("surviving hold kept"),
            b"open 2\n",
            "the readers rewrote the surviving hold"
        );
        fs::remove_dir_all(dir).expect("scratch");
    }
}

#[test]
fn reader_after_failed_release_with_hold_gone() {
    if child_delivery() {
        return;
    }
    let test = test_name("reader_after_failed_release_with_hold_gone");
    // Failed release observed at its owner: the public name
    // is still open and the hold survives. The hold then
    // disappears; the reader must see no false positive.
    {
        let dir = super::super::scratch("failed-release-hold-gone");
        let _ = super::super::fact(&super::super::spawn(&dir, "native", &test));
        fs::remove_file(dir.join("deliver-native")).expect("marker");
        let writer = super::super::fact(&super::super::spawn_env(
            &dir,
            "native",
            &test,
            &[("SIM_WORLD_NATIVE_FAIL_HOLD_UNLINK", "1")],
        ));
        assert_eq!(
            super::super::value(&writer, "reason"),
            "native-unretained",
            "{writer}"
        );
        assert!(
            fs::read(dir.join("repair-deliver-native"))
                .expect("public")
                .starts_with(b"open "),
            "the failed release settled the public name"
        );
        fs::remove_file(dir.join("repair-deliver-native.hold")).expect("hold disappears");
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
        assert_eq!(
            super::super::value(&cold, "reason"),
            "native-uncommitted",
            "{cold}"
        );
        assert_eq!(super::super::value(&cold, "noop"), "-", "{cold}");
        // A retry writer settles the still-open record; only
        // then does the reader match the publication.
        let retry = super::super::fact(&super::super::spawn(&dir, "native", &test));
        assert_eq!(super::super::value(&retry, "noop"), "false", "{retry}");
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        fs::remove_dir_all(dir).expect("scratch");
    }
    // Positive control: a failed release whose public name
    // already carries the durable done body - the hold
    // disappearing changes nothing; the reader matches.
    {
        let dir = super::super::scratch("failed-release-done-gone");
        let _ = super::super::fact(&super::super::spawn(&dir, "native", &test));
        fs::remove_file(dir.join("deliver-native")).expect("marker");
        let writer = super::super::fact(&super::super::spawn_env(
            &dir,
            "native",
            &test,
            &[("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE", "1")],
        ));
        assert_eq!(
            super::super::value(&writer, "reason"),
            "native-unretained",
            "{writer}"
        );
        assert!(
            fs::read(dir.join("repair-deliver-native"))
                .expect("public")
                .starts_with(b"done "),
            "the public name is not done"
        );
        fs::remove_file(dir.join("repair-deliver-native.hold")).expect("hold disappears");
        let cold = super::super::fact(&super::super::spawn(&dir, "fixed", &test));
        assert_eq!(super::super::value(&cold, "noop"), "true", "{cold}");
        fs::remove_dir_all(dir).expect("scratch");
    }
}
