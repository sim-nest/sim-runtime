// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The operative Linux duty binds to the native
//! caller, not to the log text. The same qualified
//! inputs seal `LinuxNative` under the native
//! layout; reassigning the duty to the portable
//! caller (the same log, `LinuxBoundary::Absent`)
//! does not produce a native seal.

#[test]
fn operative_clauses_bind_the_native_caller() {
    let inputs = super::linux_stage_lines::qualified_inputs();
    let native =
        super::super::derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
            .expect("native layout");
    assert_eq!(native.domain, super::super::SealDomain::LinuxNative);
    assert_eq!(
        native.linux_supports(),
        Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10])
    );
    // The portable caller layout: identical log,
    // identical state, only the evidence boundary
    // reassigned. The duty does not follow the log.
    let mut portable = inputs;
    portable.2.linux = super::super::LinuxBoundary::Absent;
    let ported = super::super::derive_completion(
        &portable.0,
        &portable.1,
        &portable.2,
        &portable.3,
        &portable.4,
    );
    match ported {
        Ok(seal) => {
            assert_eq!(seal.domain, super::super::SealDomain::PortableClosed);
            assert_eq!(seal.linux_supports(), None);
        }
        Err(gaps) => {
            // The refusal is on the Linux-bound
            // clauses themselves - the transfer
            // scope and the fresh record - not on
            // the log's supports.
            assert!(
                gaps.iter().any(|gap| gap.reason == "transfer-scope"),
                "portable layout lost the transfer clause: {gaps:?}"
            );
            assert!(
                gaps.iter()
                    .any(|gap| gap.reason == "fresh-record-unreadable"),
                "portable layout lost the fresh clause: {gaps:?}"
            );
        }
    }
}
