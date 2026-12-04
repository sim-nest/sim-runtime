// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! M5 closure for one installed protected component.
//!
//! The performer receipts the installation credential. The checker reads that
//! raw receipt back from the journal and loads the installed image. A receipt
//! that names only the artifact identity does not authorize closure.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sim_kernel::{CapabilityName, Datum};
use sim_lib_journal::MemoryBackend;
use sim_lib_operation_gate::{
    FencedDispatch, LeaseWindow, LifecyclePerformer, LifecyclePerformerResponse, OperationError,
    OperationGrant, OperationIntent, OperationLifecycle, OperationOutcome, PostconditionObserver,
    PostconditionRequest, PostconditionResponse, ReplayPolicy,
};

use super::WorldError;
use super::issue::{self, Installed, Qualified};

use std::collections::BTreeMap;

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

static SESSIONS: Mutex<BTreeMap<String, Session>> = Mutex::new(BTreeMap::new());

pub(crate) struct Closed {
    pub(crate) class: &'static str,
    pub(crate) calls: u64,
    pub(crate) passes: u64,
}

/// Closes the installed component through the operation lifecycle.
///
/// # Errors
/// Returns an error when the lifecycle outcome is not verified.
pub(crate) fn close_m5(qualified: &Qualified, installed: &Installed) -> Result<Closed, WorldError> {
    let credential = super::hex(&installed.credential.bytes);
    let session = session_for(&credential);
    let pass = session.passes.fetch_add(1, Ordering::SeqCst);
    let acquired = 1 + u64::try_from(pass).unwrap_or(u64::MAX).saturating_mul(100);
    let expires = acquired.saturating_add(99);
    let intent = OperationIntent::new(
        "world/protected-produce",
        Datum::String(super::hex(&qualified.source.bytes)),
        Datum::String(credential.clone()),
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
        credential: credential.clone(),
        artifact: super::hex(&qualified.artifact.bytes),
    };
    let mut checker = Checker {
        backend: Arc::clone(&session.backend),
        credential,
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

struct Producer {
    calls: Arc<AtomicUsize>,
    credential: String,
    artifact: String,
}

impl LifecyclePerformer for Producer {
    fn identity(&self) -> Datum {
        Datum::String("performer/protected-producer".to_owned())
    }

    fn perform(&mut self, _dispatch: &FencedDispatch) -> LifecyclePerformerResponse {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let authorized = issue::load_image(&self.credential)
            .and_then(|image| issue::qualify(&image).ok())
            .is_some_and(|qualified| super::hex(&qualified.artifact.bytes) == self.artifact);
        let receipt = if authorized {
            Datum::String(self.credential.clone())
        } else {
            Datum::String("unbound".to_owned())
        };
        LifecyclePerformerResponse::Receipt(receipt)
    }
}

struct Checker {
    backend: Arc<MemoryBackend>,
    credential: String,
}

impl PostconditionObserver for Checker {
    fn identity(&self) -> Datum {
        Datum::String("observer/protected-checker".to_owned())
    }

    fn observe(&mut self, request: &PostconditionRequest) -> PostconditionResponse {
        let Some(receipt_id) = request.receipt() else {
            return absent();
        };
        let raw = OperationLifecycle::from_shared(Arc::clone(&self.backend))
            .record(request.operation())
            .ok()
            .flatten()
            .and_then(|record| {
                record
                    .receipts()
                    .iter()
                    .find(|receipt| receipt.id() == receipt_id)
                    .map(|receipt| receipt.raw().clone())
            });
        let Some(raw) = raw else {
            return absent();
        };
        let expected = Datum::String(self.credential.clone());
        if issue::receipt_authorizes(&raw, &self.credential) && request.expected() == &expected {
            PostconditionResponse::Satisfied {
                observed: expected,
                evidence: Datum::String("checker/installed-artifact".to_owned()),
            }
        } else {
            PostconditionResponse::NotSatisfied {
                observed: Datum::String("mismatch".to_owned()),
                evidence: Datum::String("checker/mismatch".to_owned()),
            }
        }
    }
}

fn absent() -> PostconditionResponse {
    PostconditionResponse::NotSatisfied {
        observed: Datum::String("absent".to_owned()),
        evidence: Datum::String("checker/before-receipt".to_owned()),
    }
}

fn operation_error(error: OperationError) -> WorldError {
    WorldError::Qualification(error.to_string())
}
