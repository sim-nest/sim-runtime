// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Ordinary roles observed on one installed succession. The Git role owns
//! a landed postimage, the validation role owns the two stage observations,
//! and the retained Cargo executable matches the tool that built World.
//! Completion reopens that decision without executing a tool.

use std::fs::OpenOptions;
use std::io::Read;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::completion::{AuthorityTransfer, AuthorityTransferId, NativeStageProof};

const ROLES: [(&str, &str, &str); 3] = [
    ("r4-converge", "cargo", "model/direction"),
    ("r5-land", "git", "model/landing"),
    ("r2-observe", "validation", "model/snapshot"),
];

fn decision() -> Result<Datum, WorldError> {
    let mut document = String::from("transfer world/responsibility-transfer-v1\n");
    for (id, role, provider) in ROLES {
        document.push_str(&format!(
            "\nresponsibility {id}\nscope portable\nentrypoint cli/main/world\nprevious {role}\n\
             disposition retain\ncallers 1\nevidence none\nrole {role}\ngrant cap/world\n\
             provider {provider}\ncredential none\n"
        ));
    }
    let record = crate::transfer::run(&document)?;
    if retained_decision(&record) {
        Ok(record)
    } else {
        Err(refusal("transfer-role"))
    }
}

fn retained_decision(record: &Datum) -> bool {
    let Datum::Node { tag, fields } = record else {
        return false;
    };
    let count = crate::query::count_datum;
    let expected = [
        ("effects", count(0)),
        ("evidence", Datum::String(String::new())),
        ("opened", count(0)),
        ("resident", Datum::Bool(true)),
        (
            "responsibilities",
            Datum::String(ROLES.map(|(id, _, _)| id).join(",")),
        ),
        ("retained", count(ROLES.len() as u64)),
        ("retired", count(0)),
        (
            "roles",
            Datum::String(ROLES.map(|(_, role, _)| role).join(",")),
        ),
        ("scope", Datum::String("portable".into())),
        ("seal", Datum::String("unclaimed".into())),
        ("subprocesses", count(0)),
        ("transfers", count(ROLES.len() as u64)),
    ];
    tag.as_qualified_str() == "world/transfer-v1"
        && fields.len() == expected.len()
        && expected.into_iter().all(|(key, value)| {
            fields
                .iter()
                .any(|(k, v)| k.as_qualified_str() == key && v == &value)
        })
}

fn refusal(reason: &str) -> WorldError {
    WorldError::Qualification(reason.to_owned())
}

fn current(occurrence: &str) -> bool {
    occurrence.len() == 64
        && super::read_succession()
            .is_some_and(|log| crate::succeed::occurrence_of(&log) == occurrence)
}

fn bond(occurrence: &str, record: &Datum) -> Result<String, WorldError> {
    let identity = record.content_id().map_err(|_| refusal("transfer-role"))?;
    let bytes = identity
        .bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    Ok(format!(
        "ordinary-transfer-v1|{occurrence}|{}:{bytes}|{}",
        identity.algorithm,
        env!("SIM_WORLD_CARGO_SHA256")
    ))
}

fn persisted(body: &str) -> bool {
    super::recorded_pairs()
        .iter()
        .any(|(_, saved)| saved == body)
}

/// Retains the portable decision under the installed occurrence's stage owner.
/// A replay observes the already recorded decision without issuing it again.
pub(crate) fn retain(occurrence: &str, cargo: &Path) -> Result<Datum, WorldError> {
    if super::publication_is_nested() || !current(occurrence) {
        return Err(refusal("transfer-occurrence"));
    }
    if super::observation_root().is_none() {
        return Err(refusal("transfer-occurrence"));
    }
    if crate::completion::artifacts_for_occurrence(occurrence).is_empty() {
        return Err(refusal("transfer-git"));
    }
    if NativeStageProof::recorded_for(occurrence).is_none() {
        return Err(refusal("transfer-validation"));
    }
    let record = decision()?;
    if !build_cargo(cargo) {
        return Err(refusal("transfer-cargo"));
    }
    let body = bond(occurrence, &record)?;
    if !persisted(&body) {
        if !current(occurrence) {
            return Err(refusal("transfer-occurrence"));
        }
        super::ExecutionBond::issue(&body);
        if !persisted(&body) {
            return Err(refusal("transfer-storage"));
        }
    }
    Ok(Datum::Node {
        tag: Symbol::qualified("world", "retained-transfer-v1"),
        fields: vec![
            (
                Symbol::new("cargo-sha256"),
                Datum::String(env!("SIM_WORLD_CARGO_SHA256").into()),
            ),
            (Symbol::new("decision"), record),
            (
                Symbol::new("occurrence"),
                Datum::String(occurrence.to_owned()),
            ),
        ],
    })
}

/// Projects the same ordinary decision into the native completion domain.
pub(crate) fn recorded(
    occurrence: &str,
    landed: bool,
    stages: Option<&NativeStageProof>,
) -> Vec<AuthorityTransfer> {
    if !landed
        || !stages.is_some_and(|proof| {
            proof.stage_one.stage.occurrence == occurrence
                && proof.cold.stage.occurrence == occurrence
        })
        || !current(occurrence)
    {
        return Vec::new();
    }
    let Ok(record) = decision() else {
        return Vec::new();
    };
    if !bond(occurrence, &record).is_ok_and(|body| persisted(&body)) {
        return Vec::new();
    }
    ROLES
        .into_iter()
        .map(|(id, role, _)| AuthorityTransfer {
            id: AuthorityTransferId {
                value: id.to_owned(),
            },
            scope: "linux".to_owned(),
            caller_zero: false,
            retained_role: Some(role.to_owned()),
            native_credential: false,
        })
        .collect()
}

fn build_cargo(path: &Path) -> bool {
    let expected: u64 = env!("SIM_WORLD_CARGO_LENGTH")
        .parse()
        .expect("build length");
    let Ok(path) = path.canonicalize() else {
        return false;
    };
    let eligible = |meta: &std::fs::Metadata| {
        meta.is_file() && meta.permissions().mode() & 0o111 != 0 && meta.len() == expected
    };
    if !std::fs::metadata(&path).is_ok_and(|meta| eligible(&meta)) {
        return false;
    }
    let Ok(file) = OpenOptions::new()
        .read(true)
        .custom_flags(
            (rustix::fs::OFlags::NONBLOCK
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::NOCTTY)
                .bits() as i32,
        )
        .open(path)
    else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if !eligible(&meta) {
        return false;
    }
    let mut hash = Sha256::new();
    matches!(std::io::copy(&mut file.take(expected + 1), &mut hash), Ok(n) if n == expected)
        && format!("{:x}", hash.finalize()) == env!("SIM_WORLD_CARGO_SHA256")
}
