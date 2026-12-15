// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Product-purpose grant distinct from issuer qualification.
//!
//! The grant identity binds the authority, the purpose, revocation, expiry,
//! and the instant. Authorization recomputes that identity and refuses a
//! diagnostic authority, a foreign purpose, the issuer's own authority, a
//! revoked grant, and an expired grant.

use sim_kernel::{ContentId, Datum};

use super::WorldError;

pub(crate) struct ProductPurposeGrant {
    pub(crate) id: ContentId,
    pub(crate) purpose: String,
    pub(super) authority: String,
    revoked: bool,
    expires: u64,
    now: u64,
}

impl ProductPurposeGrant {
    /// Issues the grant described by `request`.
    ///
    /// # Errors
    /// Returns an error when the grant datum has no content identity.
    pub(super) fn issue(request: &super::Receiver) -> Result<Self, WorldError> {
        let authority = request.authority.clone();
        let purpose = request.purpose.clone();
        let revoked = request.purpose_revoked;
        let expires = request.purpose_expires;
        let now = request.now;
        let id = super::identify(binding(&authority, &purpose, revoked, expires, now))?;
        Ok(Self {
            id,
            purpose,
            authority,
            revoked,
            expires,
            now,
        })
    }

    /// Recomputes the grant identity and applies its authority.
    ///
    /// # Errors
    /// Returns an error when the identity does not match or the authority
    /// does not admit this instant.
    pub(crate) fn authorize(&self) -> Result<(), WorldError> {
        let again = super::identify(self.binding())?;
        if again != self.id {
            return Err(reason("grant-identity"));
        }
        if self.purpose.is_empty() {
            return Err(reason("missing-purpose"));
        }
        if self.authority == super::DIAGNOSTIC_AUTHORITY
            || self.purpose == super::MODEL_CANARY
            || self.purpose == super::MODEL_DOMAIN
        {
            return Err(reason("diagnostic-purpose"));
        }
        if self.purpose != super::PRODUCT_PURPOSE {
            return Err(reason("wrong-purpose"));
        }
        if self.authority != super::PURPOSE_AUTHORITY {
            return Err(reason("wrong-authority"));
        }
        if self.revoked {
            return Err(reason("revoked-purpose"));
        }
        if self.now >= self.expires {
            return Err(reason("expired-purpose"));
        }
        Ok(())
    }

    fn binding(&self) -> Datum {
        binding(
            &self.authority,
            &self.purpose,
            self.revoked,
            self.expires,
            self.now,
        )
    }
}

fn binding(authority: &str, purpose: &str, revoked: bool, expires: u64, now: u64) -> Datum {
    super::node(
        "product-purpose-v1",
        vec![
            ("authority", Datum::String(authority.to_owned())),
            ("expires", Datum::String(expires.to_string())),
            ("now", Datum::String(now.to_string())),
            ("purpose", Datum::String(purpose.to_owned())),
            ("revoked", Datum::Bool(revoked)),
        ],
    )
}

fn reason(text: &str) -> WorldError {
    WorldError::Qualification(text.to_owned())
}
