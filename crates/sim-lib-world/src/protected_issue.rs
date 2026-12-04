// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Private issuance and the installation store for one component image.
//!
//! Installation stores the image only after the issuer qualification and the
//! product-purpose grant both check. The installation credential is the
//! content identity of that store record. It is not the artifact identity.

use std::collections::BTreeMap;
use std::sync::Mutex;

use sim_kernel::{ContentId, Datum};

use super::{PRODUCT_PURPOSE, ProductPurposeGrant, Receiver, WorldError};

const AUTHORITY: &str = "issuer/private-component";

static STORE: Mutex<BTreeMap<String, Record>> = Mutex::new(BTreeMap::new());

struct Record {
    image: Vec<u8>,
    expires_at: u64,
    revoked: bool,
}

#[derive(Clone)]
pub(crate) struct Qualified {
    pub(crate) image: Vec<u8>,
    pub(crate) input: String,
    pub(crate) qualification: ContentId,
    pub(crate) artifact: ContentId,
    pub(crate) source: ContentId,
}

pub(crate) struct Installed {
    pub(crate) credential: ContentId,
}

/// Qualifies one generated image.
///
/// # Errors
/// Returns an error when the image sections are not the provider source, the
/// caller input, and the config export.
pub(crate) fn qualify(image: &[u8]) -> Result<Qualified, WorldError> {
    let parsed = parse(image)?;
    if parsed.source != super::provider_source().as_bytes() {
        return Err(WorldError::Qualification(
            "issuer refused the provider source".to_owned(),
        ));
    }
    let input = std::str::from_utf8(parsed.input)
        .map_err(|_| WorldError::Qualification("issuer refused the input".to_owned()))?;
    if input.is_empty() {
        return Err(WorldError::Qualification("missing-input".to_owned()));
    }
    let export = std::str::from_utf8(parsed.export)
        .map_err(|_| WorldError::Qualification("issuer refused the export".to_owned()))?;
    if !export.contains(super::config_export().as_str()) {
        return Err(WorldError::Qualification(
            "issuer refused the shape export".to_owned(),
        ));
    }
    let artifact = super::identify(Datum::Bytes(image.to_vec()))?;
    let source = super::identify(Datum::String(super::provider_source().to_owned()))?;
    let qualification = super::identify(super::node(
        "private-issuer-v1",
        vec![
            ("artifact", Datum::String(super::hex(&artifact.bytes))),
            ("authority", Datum::String(AUTHORITY.to_owned())),
            ("source", Datum::String(super::hex(&source.bytes))),
        ],
    ))?;
    Ok(Qualified {
        image: image.to_vec(),
        input: input.to_owned(),
        qualification,
        artifact,
        source,
    })
}

/// Returns the installation credential for one qualified image.
///
/// # Errors
/// Returns an error when the credential datum has no content identity.
pub(crate) fn installation_id(
    qualified: &Qualified,
    expires_at: u64,
    revoked: bool,
) -> Result<ContentId, WorldError> {
    super::identify(super::node(
        "installed-component-v1",
        vec![
            (
                "artifact",
                Datum::String(super::hex(&qualified.artifact.bytes)),
            ),
            ("expires", Datum::String(expires_at.to_string())),
            (
                "qualification",
                Datum::String(super::hex(&qualified.qualification.bytes)),
            ),
            ("revoked", Datum::Bool(revoked)),
        ],
    ))
}

/// Stores a qualified image when the product-purpose grant authorizes it.
///
/// # Errors
/// Returns an error when the grant is not the product purpose or the image
/// no longer qualifies.
pub(crate) fn install(
    qualified: &Qualified,
    grant: &ProductPurposeGrant,
    request: &Receiver,
) -> Result<Installed, WorldError> {
    if grant.purpose != PRODUCT_PURPOSE {
        return Err(WorldError::Qualification("wrong-purpose".to_owned()));
    }
    let again = qualify(&qualified.image)?;
    if again.qualification != qualified.qualification {
        return Err(WorldError::Qualification(
            "issuer refused the image".to_owned(),
        ));
    }
    let credential = installation_id(
        &again,
        request.credential_expires,
        request.credential_revoked,
    )?;
    if credential == again.artifact {
        return Err(WorldError::Qualification(
            "installation credential collided with the artifact".to_owned(),
        ));
    }
    let mut store = STORE.lock().unwrap_or_else(|error| error.into_inner());
    store.insert(
        super::hex(&credential.bytes),
        Record {
            image: again.image,
            expires_at: request.credential_expires,
            revoked: request.credential_revoked,
        },
    );
    Ok(Installed { credential })
}

/// Admits a credential presented to the installation store.
///
/// # Errors
/// Returns the receiver reason when the credential is missing, unknown,
/// revoked, or expired.
pub(crate) fn admit(
    installed: &Installed,
    presented: Option<&ContentId>,
    now: u64,
) -> Result<(), &'static str> {
    let Some(presented) = presented else {
        return Err("missing-credential");
    };
    let store = STORE.lock().unwrap_or_else(|error| error.into_inner());
    let Some(record) = store.get(&super::hex(&presented.bytes)) else {
        return Err("wrong-credential");
    };
    if presented != &installed.credential {
        return Err("wrong-credential");
    }
    if record.revoked {
        return Err("revoked-credential");
    }
    if now >= record.expires_at {
        return Err("expired-credential");
    }
    Ok(())
}

/// Loads the image bytes installed under one credential.
pub(crate) fn load_image(credential: &str) -> Option<Vec<u8>> {
    let store = STORE.lock().unwrap_or_else(|error| error.into_inner());
    store.get(credential).map(|record| record.image.clone())
}

/// Reports whether a durable receipt raw value authorizes the installed image.
pub(crate) fn receipt_authorizes(raw: &Datum, credential: &str) -> bool {
    let Datum::String(text) = raw else {
        return false;
    };
    if text != credential {
        return false;
    }
    let Some(image) = load_image(credential) else {
        return false;
    };
    let Ok(qualified) = qualify(&image) else {
        return false;
    };
    let store = STORE.lock().unwrap_or_else(|error| error.into_inner());
    let Some(record) = store.get(credential) else {
        return false;
    };
    installation_id(&qualified, record.expires_at, record.revoked)
        .ok()
        .is_some_and(|id| super::hex(&id.bytes) == credential)
}

/// Reads the installed image back and qualifies it again.
///
/// # Errors
/// Returns an error when the credential is not installed or the stored image
/// no longer qualifies.
pub(crate) fn load(credential: &ContentId) -> Result<Qualified, WorldError> {
    let image = load_image(&super::hex(&credential.bytes))
        .ok_or_else(|| WorldError::Qualification("installed image is absent".to_owned()))?;
    qualify(&image)
}

struct Parsed<'a> {
    source: &'a [u8],
    input: &'a [u8],
    export: &'a [u8],
}

fn parse(image: &[u8]) -> Result<Parsed<'_>, WorldError> {
    let rest = image
        .strip_prefix(b"sim-protected-component-v1\n")
        .ok_or_else(|| WorldError::Qualification("issuer refused the image".to_owned()))?;
    let (source, rest) = section(rest, "source")?;
    let (input, rest) = section(rest, "input")?;
    let (export, rest) = section(rest, "export")?;
    if !rest.is_empty() {
        return Err(WorldError::Qualification(
            "issuer refused the image".to_owned(),
        ));
    }
    Ok(Parsed {
        source,
        input,
        export,
    })
}

fn section<'a>(bytes: &'a [u8], name: &str) -> Result<(&'a [u8], &'a [u8]), WorldError> {
    let prefix = format!("{name}\n");
    let rest = bytes
        .strip_prefix(prefix.as_bytes())
        .ok_or_else(|| WorldError::Qualification("issuer refused the image".to_owned()))?;
    let split = rest
        .iter()
        .position(|byte| *byte == b'\n')
        .ok_or_else(|| WorldError::Qualification("issuer refused the image".to_owned()))?;
    let len: usize = std::str::from_utf8(&rest[..split])
        .ok()
        .and_then(|text| text.parse().ok())
        .ok_or_else(|| WorldError::Qualification("issuer refused the image".to_owned()))?;
    let body_at = split + 1;
    let end = body_at
        .checked_add(len)
        .ok_or_else(|| WorldError::Qualification("issuer refused the image".to_owned()))?;
    if rest.len() < end + 1 || rest[end] != b'\n' {
        return Err(WorldError::Qualification(
            "issuer refused the image".to_owned(),
        ));
    }
    Ok((&rest[body_at..end], &rest[end + 1..]))
}
