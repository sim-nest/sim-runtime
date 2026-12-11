// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Native profile of one closed succession.
//!
//! A portable export stays absent. `linux native` upgrades only a portable
//! closure; it does not close an open succession by itself.

use super::{Export, First};

pub(super) fn tokens(export: &Export, first: &First) -> (&'static str, &'static str) {
    if export.linux && first.closed == "portable" {
        ("native", "linux")
    } else {
        ("absent", first.closed)
    }
}
