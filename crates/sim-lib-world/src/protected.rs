// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Protected production from the retained world graph through M5 closure.
//!
//! The issuer qualification and the product-purpose grant are different
//! objects. The grant binds its authority. The component image is a generated
//! dispatch, and the final artifact is the M5 identity of executing that
//! dispatch. Changed facts propagate through the retained closure.

use sha2::{Digest, Sha256};
use sim_incremental_core::projection::FactId;
use sim_kernel::{ContentId, Datum, Symbol};

use super::{SOURCE_FACT, WorldError, WorldProduct};

// The published package has no parent repository. This copy is the
// toolchain text whose digest the record reports. Workspace tests
// compare it with the repository pin.
const TOOLCHAIN: &str = include_str!("toolchain.toml");

pub(crate) const PRODUCT_PURPOSE: &str = "world/product-use-v1";
pub(crate) const PREVIOUS_OBSERVATION: &str = "retained-baseline";
pub(crate) const MODEL_CANARY: &str = "world/model-canary";
pub(crate) const MODEL_DOMAIN: &str = "world/model-domain-use-v1";
pub(crate) const PURPOSE_AUTHORITY: &str = "issuer/product-purpose";
pub(crate) const PROTECTED_PRODUCER: &str = "performer/protected-producer";
pub(crate) use issue::AUTHORITY as PRIVATE_ISSUER;
pub(crate) const DIAGNOSTIC_AUTHORITY: &str = "issuer/diagnostic";

#[path = "protected_close.rs"]
mod close;
#[path = "protected_codegen.rs"]
mod codegen;
#[path = "protected_frozen.rs"]
mod frozen;
#[path = "protected_grant.rs"]
mod grant;
#[path = "protected_issue.rs"]
mod issue;
#[path = "protected_project.rs"]
mod project;
#[path = "protected_use.rs"]
mod retained_use;

pub(crate) use codegen::component_image;
pub(crate) use grant::ProductPurposeGrant;

fn provider_source() -> &'static str {
    crate::provider::PROVIDER_SOURCE
}

/// Runs one protected production from the loaded world command.
///
/// # Errors
/// Returns an error when the retained graph, the generated image, or the
/// operation lifecycle cannot be represented.
pub(crate) fn command(
    product: &WorldProduct,
    input: &str,
    defect: &str,
) -> Result<Datum, WorldError> {
    let (facts, conclusions) = retained_graph(product)?;
    frozen::classify(input)?;
    let request = match Receiver::prepare(defect) {
        Ok(request) => request,
        Err(reason) => {
            return Ok(refusal(
                reason,
                &conclusions,
                facts,
                Datum::Nil,
                Datum::Nil,
                false,
            ));
        }
    };
    if request.purpose.is_empty() {
        return Ok(refusal(
            "missing-purpose",
            &conclusions,
            facts,
            Datum::Nil,
            Datum::Nil,
            false,
        ));
    }
    let purpose = ProductPurposeGrant::issue(&request)?;
    let grant_id = Datum::String(hex(&purpose.id.bytes));
    match purpose.authorize() {
        Ok(()) => {}
        Err(WorldError::Qualification(reason)) => {
            return Ok(refusal(
                &reason,
                &conclusions,
                facts,
                Datum::Nil,
                grant_id,
                false,
            ));
        }
        Err(error) => return Err(error),
    }
    let image = match component_image(input) {
        Ok(image) => image,
        Err(WorldError::Qualification(reason))
            if reason == "missing-input" || reason == "input budget exceeded" =>
        {
            return Ok(refusal(
                &reason,
                &conclusions,
                facts,
                Datum::Nil,
                grant_id,
                false,
            ));
        }
        Err(error) => return Err(error),
    };
    let issued = issue::qualify(&image)?;
    let component = Datum::String(hex(&issued.artifact.bytes));
    let installed = match issue::install(&issued, &purpose, &request) {
        Ok(installed) => installed,
        Err(WorldError::Qualification(reason)) => {
            return Ok(refusal(
                &reason,
                &conclusions,
                facts,
                component,
                grant_id,
                false,
            ));
        }
        Err(error) => return Err(error),
    };
    let presented = request.presented(&installed.credential, &issued.artifact)?;
    if let Err(reason) = issue::admit(&installed, presented.as_ref(), request.now) {
        return Ok(refusal(
            reason,
            &conclusions,
            facts,
            component,
            grant_id,
            false,
        ));
    }
    let policy = product.policy(FactId::new(SOURCE_FACT)?);
    if request.require_confinement || policy.requires_confinement {
        return Ok(refusal(
            "confinement-absent",
            &conclusions,
            facts,
            component,
            grant_id,
            false,
        ));
    }
    let used = issue::load(&installed.credential)?;
    if used.qualification != issued.qualification {
        return Err(WorldError::Qualification(
            "installed image failed issuer qualification".to_owned(),
        ));
    }
    let closed = close::close_m5(product, &issued, &installed)?;
    retained_use::observe(&used, &purpose, &installed, &closed)?;
    Ok(production(ProductionFace {
        facts,
        conclusions,
        source: issued.source,
        component: issued.artifact,
        artifact: closed.artifact.clone(),
        issuer: issued.qualification,
        purpose,
        credential: installed.credential,
        compared: closed.compared.clone(),
        closed,
    }))
}

struct Receiver {
    purpose: String,
    authority: String,
    purpose_revoked: bool,
    purpose_expires: u64,
    credential_revoked: bool,
    credential_expires: u64,
    now: u64,
    require_confinement: bool,
    presented_kind: Presented,
}

impl Receiver {
    fn prepare(defect: &str) -> Result<Self, &'static str> {
        let mut receiver = Self {
            purpose: PRODUCT_PURPOSE.to_owned(),
            authority: PURPOSE_AUTHORITY.to_owned(),
            purpose_revoked: false,
            purpose_expires: 100,
            credential_revoked: false,
            credential_expires: 100,
            now: 1,
            require_confinement: false,
            presented_kind: Presented::Installed,
        };
        match defect {
            "" => {}
            "missing-purpose" => receiver.purpose.clear(),
            "wrong-purpose" => receiver.purpose = "world/other".to_owned(),
            "wrong-authority" => receiver.authority = "issuer/private-component".to_owned(),
            "diagnostic-canary" => {
                receiver.purpose = MODEL_CANARY.to_owned();
                receiver.authority = DIAGNOSTIC_AUTHORITY.to_owned();
            }
            "diagnostic-domain" => {
                receiver.purpose = MODEL_DOMAIN.to_owned();
                receiver.authority = DIAGNOSTIC_AUTHORITY.to_owned();
            }
            "revoked-purpose" => receiver.purpose_revoked = true,
            "expired-purpose" => receiver.now = 100,
            "missing-credential" => receiver.presented_kind = Presented::Missing,
            "wrong-credential" => receiver.presented_kind = Presented::Wrong,
            "revoked-credential" => receiver.credential_revoked = true,
            "expired-credential" => {
                receiver.credential_expires = 1;
                receiver.now = 1;
            }
            "confined" => receiver.require_confinement = true,
            _ => return Err("unknown-defect"),
        }
        Ok(receiver)
    }

    fn presented(
        &self,
        credential: &ContentId,
        artifact: &ContentId,
    ) -> Result<Option<ContentId>, WorldError> {
        match self.presented_kind {
            Presented::Installed => Ok(Some(credential.clone())),
            Presented::Missing => Ok(None),
            Presented::Wrong => Ok(Some(artifact.clone())),
        }
    }
}

enum Presented {
    Installed,
    Missing,
    Wrong,
}

struct ProductionFace {
    facts: usize,
    conclusions: Vec<String>,
    source: ContentId,
    component: ContentId,
    artifact: ContentId,
    issuer: ContentId,
    purpose: ProductPurposeGrant,
    credential: ContentId,
    compared: project::Compared,
    closed: close::Closed,
}

fn production(face: ProductionFace) -> Datum {
    let ProductionFace {
        facts,
        conclusions,
        source,
        component,
        artifact,
        issuer,
        purpose,
        credential,
        compared,
        closed,
    } = face;
    let facts = if compared.graph_facts == 0 {
        facts
    } else {
        compared.graph_facts
    };
    let conclusions = if compared.graph_conclusions.is_empty() {
        conclusions
    } else {
        compared.graph_conclusions.clone()
    };
    node(
        "protected-production-v1",
        vec![
            ("affected", strings(&compared.affected)),
            ("artifact", Datum::String(hex(&artifact.bytes))),
            ("basis", count_u64(u64::from(compared.basis))),
            (
                "baseline-digest",
                Datum::String(hex(&compared.baseline.bytes)),
            ),
            ("changed", Datum::Bool(compared.changed)),
            ("changed-facts", strings(&compared.changed_facts)),
            (
                "checker",
                Datum::String("observer/protected-checker".to_owned()),
            ),
            ("child", Datum::String(PROTECTED_PRODUCER.to_owned())),
            ("closure", Datum::String(closed.class.to_owned())),
            ("component", Datum::String(hex(&component.bytes))),
            ("conclusions", strings(&conclusions)),
            ("confinement", Datum::String("not-required".to_owned())),
            ("credential", Datum::String(hex(&credential.bytes))),
            ("digest", Datum::String(hex(&compared.digest.bytes))),
            ("effects", query_count(0)),
            ("explanations", strings(&compared.explanations)),
            ("graph-conclusions", count(conclusions.len())),
            ("graph-facts", count(facts)),
            ("issuer", Datum::String(hex(&issuer.bytes))),
            ("kind", Datum::String(compared.kind.clone())),
            ("oracle", Datum::String(compared.oracle.clone())),
            (
                "package",
                Datum::String(env!("CARGO_PKG_VERSION").to_owned()),
            ),
            (
                "parent",
                Datum::String("holder/protected-parent".to_owned()),
            ),
            ("passes", count_u64(closed.passes)),
            ("performer-calls", count_u64(closed.calls)),
            ("projected", Datum::Bool(true)),
            (
                "provider-code",
                Datum::String(compared.provider_code.clone()),
            ),
            ("purpose", Datum::String(purpose.purpose)),
            ("purpose-grant", Datum::String(hex(&purpose.id.bytes))),
            ("revision", count_u64(compared.revision)),
            (
                "shape",
                Datum::String(crate::provider::config_symbol().as_qualified_str()),
            ),
            ("source", Datum::String(hex(&source.bytes))),
            (
                "toolchain",
                Datum::String(hex(Sha256::digest(TOOLCHAIN.as_bytes()).as_slice())),
            ),
            ("witness", Datum::String(hex(&compared.digest.bytes))),
        ],
    )
}

fn refusal(
    reason: &str,
    conclusions: &[String],
    facts: usize,
    artifact: Datum,
    purpose_grant: Datum,
    projected: bool,
) -> Datum {
    node(
        "protected-refusal-v1",
        vec![
            ("artifact", artifact),
            ("closure", Datum::String("refused".to_owned())),
            ("graph-conclusions", count(conclusions.len())),
            ("graph-facts", count(facts)),
            ("projected", Datum::Bool(projected)),
            ("purpose-grant", purpose_grant),
            ("reason", Datum::String(reason.to_owned())),
        ],
    )
}

fn retained_graph(product: &WorldProduct) -> Result<(usize, Vec<String>), WorldError> {
    let facts = product.state.closure.fact_count();
    let conclusions = product
        .state
        .closure
        .conclusions()
        .map(|conclusion| conclusion.as_str().to_owned())
        .collect::<Vec<_>>();
    if facts == 0 || conclusions.is_empty() {
        return Err(WorldError::Qualification(
            "retained graph is empty".to_owned(),
        ));
    }
    Ok((facts, conclusions))
}

fn node(name: &str, fields: Vec<(&str, Datum)>) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", name),
        fields: fields
            .into_iter()
            .map(|(name, value)| (Symbol::new(name), value))
            .collect(),
    }
}

fn strings(values: &[String]) -> Datum {
    Datum::Vector(values.iter().cloned().map(Datum::String).collect())
}

fn count(value: usize) -> Datum {
    query_count(u64::try_from(value).unwrap_or(u64::MAX))
}

fn count_u64(value: u64) -> Datum {
    query_count(value)
}

fn query_count(value: u64) -> Datum {
    crate::query::count_datum(value)
}

fn identify(value: Datum) -> Result<ContentId, WorldError> {
    value
        .content_id()
        .map_err(|error| WorldError::Qualification(error.to_string()))
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

#[cfg(test)]
#[path = "protected_tests.rs"]
mod tests;
