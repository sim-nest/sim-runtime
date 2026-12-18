// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Bind verified installed production to the selected input it actually used.

use sim_kernel::Datum;

use super::{ProductPurposeGrant, WorldError, close, issue};

pub(super) fn observe(
    used: &issue::Qualified,
    grant: &ProductPurposeGrant,
    installed: &issue::Installed,
    closed: &close::Closed,
) -> Result<(), WorldError> {
    crate::stage_one::note_selected(|log| {
        let (project, change) = crate::succeed::selected_subject(log, &used.input)?;
        let text = |value: &str| Datum::String(value.to_owned());
        Some(super::node(
            "protected-use-v1",
            vec![
                ("artifact", text(&super::hex(&closed.artifact.bytes))),
                ("change", text(&change)),
                ("credential", text(&super::hex(&installed.credential.bytes))),
                ("grant", text(&grant.authority)),
                ("grant-id", text(&super::hex(&grant.id.bytes))),
                ("installed-use", text(&grant.purpose)),
                ("issuer", text(issue::AUTHORITY)),
                ("producer", text(super::PROTECTED_PRODUCER)),
                ("project", text(&project)),
                ("purpose", text(&grant.purpose)),
                (
                    "qualification",
                    text(&super::hex(&used.qualification.bytes)),
                ),
                ("shape", text(&used.export_shape)),
            ],
        ))
    })
}
