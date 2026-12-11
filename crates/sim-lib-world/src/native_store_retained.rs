// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

pub(super) fn assert_matching_retained(dir: &Path, case: &str, family: &str, test: &str) {
    let again = super::fact(&super::spawn(dir, case, test));
    assert_eq!(super::value(&again, "tag"), format!("world/{family}-v1"));
    assert_eq!(super::value(&again, "case"), case);
    assert_eq!(super::value(&again, "invokes"), "0");
    assert_eq!(super::value(&again, "effects"), "0");
    let native = super::fact(&super::spawn(dir, "native", test));
    if family == "converge" {
        assert_eq!(super::value(&native, "tag"), "world/converge-v1");
        assert_eq!(super::value(&native, "case"), "native");
        assert_eq!(super::value(&native, "invokes"), "0");
        assert_eq!(super::value(&native, "effects"), "0");
        return;
    }
    assert_eq!(
        super::value(&native, "tag"),
        format!("world/{family}-gap-v1")
    );
    assert_eq!(super::value(&native, "reason"), "native-uncommitted");
}
