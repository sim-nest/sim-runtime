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
