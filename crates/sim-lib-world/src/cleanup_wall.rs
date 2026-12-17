// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wall-clock silence of the shipped cleanup command.
//!
//! The sample is `Instant` around the traces that still hold a modeled
//! resource. Logical ticks are a different check. A zero reading is refused.
//! Five seconds is refused. This module does not clear support 9.

use std::time::Instant;

use crate::WorldError;

/// Fixed cleanup silence bound: five seconds, in nanoseconds.
pub(crate) const CEILING_NS: u64 = 5_000_000_000;

/// Reports whether one wall sample is strictly under five seconds.
///
/// Zero is not a sample. Five seconds is not under the bound.
#[must_use]
pub(crate) fn within_wall_silence(nanos: u64) -> bool {
    nanos > 0 && nanos < CEILING_NS
}

/// Nanoseconds since `started`.
///
/// A duration that does not fit in `u64` is refused.
///
/// # Errors
/// Returns an error when the elapsed nanoseconds do not fit in `u64`.
pub(crate) fn wall_nanos(started: Instant) -> Result<u64, WorldError> {
    u64::try_from(std::hint::black_box(started.elapsed()).as_nanos())
        .map_err(|_| WorldError::Qualification("cleanup wall sample does not fit".to_owned()))
}
