// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Protected production from the retained world graph through M5 closure.
//!
//! The issuer qualification and the product-purpose grant are different
//! objects. A model-canary or model-domain purpose is refused at the
//! receiver. Changed facts come from the projection digest comparison.
//! The operation lifecycle is the final artifact closure.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use sim_incremental_core::projection::FactId;
use sim_kernel::{CapabilityName, ContentId, Datum, Symbol};
use sim_lib_journal::MemoryBackend;
use sim_lib_operation_gate::{
    FencedDispatch, LeaseWindow, LifecyclePerformer, LifecyclePerformerResponse, OperationError,
    OperationGrant, OperationIntent, OperationLifecycle, OperationOutcome, PostconditionObserver,
    PostconditionRequest, PostconditionResponse, ReplayPolicy,
};

use super::{SOURCE_FACT, SOURCE_KIND, WorldError, WorldProduct};
use crate::provider::{PROVIDER_SOURCE, config_symbol};
use crate::query;

const PRODUCT_PURPOSE: &str = "world/product-use-v1";
pub(crate) const PREVIOUS_OBSERVATION: &str = "retained-baseline";
const MODEL_CANARY: &str = "world/model-canary";
const MODEL_DOMAIN: &str = "world/model-domain-use-v1";
const INPUT_BUDGET: usize = 65_536;
const TOOLCHAIN: &str = include_str!("../../../rust-toolchain.toml");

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
    let request = match Receiver::prepare(defect) {
        Ok(request) => request,
        Err(reason) => {
            return Ok(refusal(reason, &conclusions, facts, Datum::Nil, false));
        }
    };
    if let Err(reason) = request.admit_purpose() {
        return Ok(refusal(reason, &conclusions, facts, Datum::Nil, false));
    }
    let image = match component_image(input) {
        Ok(image) => image,
        Err(WorldError::Qualification(reason))
            if reason == "missing-input" || reason == "input budget exceeded" =>
        {
            return Ok(refusal(&reason, &conclusions, facts, Datum::Nil, false));
        }
        Err(error) => return Err(error),
    };
    let artifact = identify(Datum::Bytes(image.clone()))?;
    let source = identify(Datum::String(PROVIDER_SOURCE.to_owned()))?;
    let issuer = IssuerQualification::issue(&source, &artifact)?;
    let purpose = ProductPurposeGrant::issue(&request)?;
    let presented = request.presented(&artifact)?;
    let credential = InstalledCredential::bind(&artifact, &request);
    if let Err(reason) = credential.admit(presented.as_ref(), request.now) {
        return Ok(refusal(
            reason,
            &conclusions,
            facts,
            Datum::String(hex(&artifact.bytes)),
            false,
        ));
    }
    let policy = product.policy(FactId::new(SOURCE_FACT)?);
    if request.require_confinement || policy.requires_confinement {
        return Ok(refusal(
            "confinement-absent",
            &conclusions,
            facts,
            Datum::String(hex(&artifact.bytes)),
            false,
        ));
    }
    let compared = compare(product, input)?;
    let closed = close_m5(&source, &artifact, input)?;
    Ok(production(ProductionFace {
        facts,
        conclusions,
        source,
        artifact,
        issuer,
        purpose,
        credential,
        compared,
        closed,
    }))
}

/// Generates the component image from the provider source and the input bytes.
///
/// # Errors
/// Returns an error when the input is empty, over the budget, or the provider
/// source no longer contains the config constructor and Shape token.
pub(crate) fn component_image(input: &str) -> Result<Vec<u8>, WorldError> {
    if input.is_empty() {
        return Err(WorldError::Qualification("missing-input".to_owned()));
    }
    if input.len() > INPUT_BUDGET {
        return Err(WorldError::Qualification(
            "input budget exceeded".to_owned(),
        ));
    }
    if !PROVIDER_SOURCE.contains("fn config(") || !PROVIDER_SOURCE.contains("\"config-v1\"") {
        return Err(WorldError::Qualification(
            "provider source cannot generate a component".to_owned(),
        ));
    }
    let mut image = Vec::new();
    image.extend_from_slice(b"sim-protected-component-v1\n");
    write_section(&mut image, "source", PROVIDER_SOURCE.as_bytes());
    write_section(&mut image, "input", input.as_bytes());
    let export = format!("project {}\n", config_symbol().as_qualified_str());
    write_section(&mut image, "export", export.as_bytes());
    Ok(image)
}

struct IssuerQualification {
    id: ContentId,
}

impl IssuerQualification {
    fn issue(source: &ContentId, artifact: &ContentId) -> Result<Self, WorldError> {
        let id = identify(Datum::Node {
            tag: Symbol::qualified("world", "private-issuer-v1"),
            fields: vec![
                (Symbol::new("source"), Datum::String(hex(&source.bytes))),
                (Symbol::new("artifact"), Datum::String(hex(&artifact.bytes))),
            ],
        })?;
        Ok(Self { id })
    }
}

struct ProductPurposeGrant {
    id: ContentId,
    purpose: String,
}

impl ProductPurposeGrant {
    fn issue(request: &Receiver) -> Result<Self, WorldError> {
        let purpose = request.purpose.clone();
        let id = identify(Datum::Node {
            tag: Symbol::qualified("world", "product-purpose-v1"),
            fields: vec![(Symbol::new("purpose"), Datum::String(purpose.clone()))],
        })?;
        Ok(Self { id, purpose })
    }
}

struct InstalledCredential {
    id: ContentId,
    revoked: bool,
    expires_at: u64,
}

impl InstalledCredential {
    fn bind(artifact: &ContentId, request: &Receiver) -> Self {
        Self {
            id: artifact.clone(),
            revoked: request.credential_revoked,
            expires_at: request.credential_expires,
        }
    }

    fn admit(&self, presented: Option<&ContentId>, now: u64) -> Result<(), &'static str> {
        let Some(presented) = presented else {
            return Err("missing-credential");
        };
        if presented != &self.id {
            return Err("wrong-credential");
        }
        if self.revoked {
            return Err("revoked-credential");
        }
        if now >= self.expires_at {
            return Err("expired-credential");
        }
        Ok(())
    }
}

struct Receiver {
    purpose: String,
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
            "diagnostic-canary" => receiver.purpose = MODEL_CANARY.to_owned(),
            "diagnostic-domain" => receiver.purpose = MODEL_DOMAIN.to_owned(),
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

    fn presented(&self, artifact: &ContentId) -> Result<Option<ContentId>, WorldError> {
        match self.presented_kind {
            Presented::Installed => Ok(Some(artifact.clone())),
            Presented::Missing => Ok(None),
            Presented::Wrong => Ok(Some(identify(Datum::String("wrong".to_owned()))?)),
        }
    }

    fn admit_purpose(&self) -> Result<(), &'static str> {
        if self.purpose.is_empty() {
            return Err("missing-purpose");
        }
        if self.purpose == MODEL_CANARY || self.purpose == MODEL_DOMAIN {
            return Err("diagnostic-purpose");
        }
        if self.purpose != PRODUCT_PURPOSE {
            return Err("wrong-purpose");
        }
        if self.purpose_revoked {
            return Err("revoked-purpose");
        }
        if self.now >= self.purpose_expires {
            return Err("expired-purpose");
        }
        Ok(())
    }
}

enum Presented {
    Installed,
    Missing,
    Wrong,
}

struct Compared {
    digest: ContentId,
    baseline: ContentId,
    changed: bool,
    changed_facts: Vec<String>,
    affected: Vec<String>,
    explanations: Vec<String>,
}

fn compare(product: &WorldProduct, input: &str) -> Result<Compared, WorldError> {
    let before = product.project(
        SOURCE_KIND,
        SOURCE_FACT,
        Datum::String(PREVIOUS_OBSERVATION.to_owned()),
        None,
    )?;
    let after = product.project(
        SOURCE_KIND,
        SOURCE_FACT,
        Datum::String(input.to_owned()),
        None,
    )?;
    let changed = before.result.digest != after.result.digest;
    let changed_facts = if changed {
        after
            .result
            .mediated_access
            .accessed
            .iter()
            .map(|fact| fact.as_str().to_owned())
            .collect()
    } else {
        Vec::new()
    };
    let affected = after
        .result
        .affected
        .iter()
        .map(|conclusion| conclusion.as_str().to_owned())
        .collect();
    let explanations = after
        .result
        .explanations
        .iter()
        .map(|explanation| format!("{} {}", explanation.conclusion, explanation.fact))
        .collect();
    Ok(Compared {
        digest: after.result.digest.0,
        baseline: before.result.digest.0,
        changed,
        changed_facts,
        affected,
        explanations,
    })
}

struct Closed {
    class: &'static str,
    calls: u64,
    passes: u64,
}

fn close_m5(source: &ContentId, artifact: &ContentId, input: &str) -> Result<Closed, WorldError> {
    let session = session_for(&hex(&artifact.bytes));
    let pass = session.passes.fetch_add(1, Ordering::SeqCst);
    let acquired = 1 + u64::try_from(pass).unwrap_or(u64::MAX).saturating_mul(100);
    let expires = acquired.saturating_add(99);
    let source_hex = hex(&source.bytes);
    let artifact_hex = hex(&artifact.bytes);
    let intent = OperationIntent::new(
        "world/protected-produce",
        Datum::String(source_hex),
        Datum::String(artifact_hex.clone()),
        ReplayPolicy::ExactlyOnce,
    )
    .map_err(operation_error)?;
    let grant = OperationGrant::new(
        intent.id().clone(),
        CapabilityName::new("world/protected-produce"),
        Datum::String("issuer/private-component".to_owned()),
    )
    .map_err(operation_error)?;
    let mut performer = Producer {
        calls: Arc::clone(&session.calls),
        input: input.to_owned(),
        artifact: artifact_hex.clone(),
    };
    let mut checker = Checker {
        input: input.to_owned(),
        expected: artifact_hex,
    };
    let outcome = OperationLifecycle::from_shared(Arc::clone(&session.backend))
        .run(
            &intent,
            &grant,
            LeaseWindow::new(
                Datum::String("holder/protected-parent".to_owned()),
                acquired,
                expires,
            )
            .map_err(operation_error)?,
            &mut performer,
            &mut checker,
        )
        .map_err(operation_error)?;
    let class = match outcome {
        OperationOutcome::Verified { .. } => "verified",
        OperationOutcome::AlreadyTrue { .. } => "already-true",
        OperationOutcome::Diverged { .. } => "diverged",
        OperationOutcome::Uncertain { .. } => "uncertain",
    };
    if class != "verified" {
        return Err(WorldError::Qualification(format!(
            "protected production closed {class}"
        )));
    }
    Ok(Closed {
        class,
        calls: u64::try_from(session.calls.load(Ordering::SeqCst)).unwrap_or(u64::MAX),
        passes: u64::try_from(session.passes.load(Ordering::SeqCst)).unwrap_or(u64::MAX),
    })
}

struct Session {
    backend: Arc<MemoryBackend>,
    calls: Arc<AtomicUsize>,
    passes: Arc<AtomicUsize>,
}

impl Clone for Session {
    fn clone(&self) -> Self {
        Self {
            backend: Arc::clone(&self.backend),
            calls: Arc::clone(&self.calls),
            passes: Arc::clone(&self.passes),
        }
    }
}

fn session_for(key: &str) -> Session {
    let mut sessions = SESSIONS.lock().unwrap_or_else(|error| error.into_inner());
    sessions
        .entry(key.to_owned())
        .or_insert_with(|| Session {
            backend: Arc::new(MemoryBackend::new()),
            calls: Arc::new(AtomicUsize::new(0)),
            passes: Arc::new(AtomicUsize::new(0)),
        })
        .clone()
}

static SESSIONS: Mutex<BTreeMap<String, Session>> = Mutex::new(BTreeMap::new());

struct Producer {
    calls: Arc<AtomicUsize>,
    input: String,
    artifact: String,
}

impl LifecyclePerformer for Producer {
    fn identity(&self) -> Datum {
        Datum::String("performer/protected-producer".to_owned())
    }

    fn perform(&mut self, _dispatch: &FencedDispatch) -> LifecyclePerformerResponse {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let bound = component_image(&self.input)
            .ok()
            .and_then(|image| identify(Datum::Bytes(image)).ok());
        let receipt = bound
            .filter(|id| hex(&id.bytes) == self.artifact)
            .map(|_| Datum::String(self.artifact.clone()))
            .unwrap_or_else(|| Datum::String("unbound".to_owned()));
        LifecyclePerformerResponse::Receipt(receipt)
    }
}

struct Checker {
    input: String,
    expected: String,
}

impl PostconditionObserver for Checker {
    fn identity(&self) -> Datum {
        Datum::String("observer/protected-checker".to_owned())
    }

    fn observe(&mut self, request: &PostconditionRequest) -> PostconditionResponse {
        if request.receipt().is_none() {
            return PostconditionResponse::NotSatisfied {
                observed: Datum::String("absent".to_owned()),
                evidence: Datum::String("checker/before-receipt".to_owned()),
            };
        }
        let recomputed = component_image(&self.input)
            .ok()
            .and_then(|image| identify(Datum::Bytes(image)).ok());
        let expected = Datum::String(self.expected.clone());
        let matches = recomputed.is_some_and(|id| hex(&id.bytes) == self.expected)
            && request.expected() == &expected;
        if matches {
            PostconditionResponse::Satisfied {
                observed: Datum::String(self.expected.clone()),
                evidence: Datum::String("checker/protected-artifact".to_owned()),
            }
        } else {
            PostconditionResponse::NotSatisfied {
                observed: Datum::String("mismatch".to_owned()),
                evidence: Datum::String("checker/mismatch".to_owned()),
            }
        }
    }
}

struct ProductionFace {
    facts: usize,
    conclusions: Vec<String>,
    source: ContentId,
    artifact: ContentId,
    issuer: IssuerQualification,
    purpose: ProductPurposeGrant,
    credential: InstalledCredential,
    compared: Compared,
    closed: Closed,
}

fn production(face: ProductionFace) -> Datum {
    let ProductionFace {
        facts,
        conclusions,
        source,
        artifact,
        issuer,
        purpose,
        credential,
        compared,
        closed,
    } = face;
    node(
        "protected-production-v1",
        vec![
            ("affected", strings(&compared.affected)),
            ("artifact", Datum::String(hex(&artifact.bytes))),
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
            (
                "child",
                Datum::String("performer/protected-producer".to_owned()),
            ),
            ("closure", Datum::String(closed.class.to_owned())),
            ("conclusions", strings(&conclusions)),
            ("confinement", Datum::String("not-required".to_owned())),
            ("credential", Datum::String(hex(&credential.id.bytes))),
            ("digest", Datum::String(hex(&compared.digest.bytes))),
            ("effects", query::count_datum(0)),
            ("explanations", strings(&compared.explanations)),
            ("graph-conclusions", count(conclusions.len())),
            ("graph-facts", count(facts)),
            ("issuer", Datum::String(hex(&issuer.id.bytes))),
            ("kind", Datum::String(SOURCE_KIND.to_owned())),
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
            ("purpose", Datum::String(purpose.purpose)),
            ("purpose-grant", Datum::String(hex(&purpose.id.bytes))),
            ("shape", Datum::String(config_symbol().as_qualified_str())),
            ("source", Datum::String(hex(&source.bytes))),
            (
                "toolchain",
                Datum::String(hex(Sha256::digest(TOOLCHAIN.as_bytes()).as_slice())),
            ),
        ],
    )
}

fn refusal(
    reason: &str,
    conclusions: &[String],
    facts: usize,
    artifact: Datum,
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

fn write_section(image: &mut Vec<u8>, name: &str, body: &[u8]) {
    image.extend_from_slice(name.as_bytes());
    image.push(b'\n');
    image.extend_from_slice(body.len().to_string().as_bytes());
    image.push(b'\n');
    image.extend_from_slice(body);
    image.push(b'\n');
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
    query::count_datum(u64::try_from(value).unwrap_or(u64::MAX))
}

fn count_u64(value: u64) -> Datum {
    query::count_datum(value)
}

fn identify(value: Datum) -> Result<ContentId, WorldError> {
    value
        .content_id()
        .map_err(|error| WorldError::Qualification(error.to_string()))
}

fn operation_error(error: OperationError) -> WorldError {
    WorldError::Qualification(error.to_string())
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
