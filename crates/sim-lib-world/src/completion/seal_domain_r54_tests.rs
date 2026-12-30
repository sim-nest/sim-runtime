// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::{LinuxBoundary, SealDomain, derive_completion};
use super::linux_native_tests::succession_log;
use super::linux_stage_lines::inputs_for;
use super::{derive, proved};

#[test]
fn status_reader_reports_capability_candidate_and_installed_result_distinctly() {
    // One capable candidate, two exits: the
    // released portable result and the fresh
    // native exit. Capability (the Linux
    // boundary), candidate (the final world)
    // and installed result (the seal domain)
    // are reported distinctly.
    let (selected, state, evidence, checks, transfers) = inputs_for(&succession_log(true));
    let candidate = selected.final_world.clone();
    assert_eq!(evidence.linux, LinuxBoundary::Native);
    let native = derive_completion(&selected, &state, &evidence, &checks, &transfers)
        .expect("fresh native exit");
    assert_eq!(native.domain, SealDomain::LinuxNative);
    assert_eq!(native.final_world, candidate);
    // The released portable result at its scope:
    // the same candidate, a portable boundary,
    // and a PortableClosed seal - never credited
    // with the native seal.
    let portable_inputs = proved();
    assert_ne!(portable_inputs.2.linux, LinuxBoundary::Native);
    let portable = derive(&portable_inputs).expect("released portable result");
    assert_eq!(portable.final_world, candidate);
    assert_eq!(portable.domain, SealDomain::PortableClosed);
    assert_ne!(portable.digest, native.digest);
}
