// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Frozen assay comparison on the protected production path.
//!
//! A `frozen-assay-v1` input is still issued, installed, and closed through
//! the protected command. The comparison itself reads every sealed fact
//! through the semantic-text provider. Changed facts are provider digest
//! disagreements. The retained oracle is a separate refusal check, not the
//! source of those sets.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};
use sim_incremental_core::projection::{
    FederatedClosure, PackageIdentity, ProjectionEngine, ProjectionRegistry, SEMANTIC_TEXT_KIND,
    install_semantic_text_provider,
};
use sim_kernel::{ContentId, Datum};

use crate::WorldError;
use crate::provider::WorldConfigShape;

const DELTAS: [&str; 6] = ["D1", "D2", "D3", "D4", "D5", "D6"];

/// Accepts an ordinary input and a declared frozen variant.
///
/// # Errors
/// Returns an error when the input uses the frozen header but is not one of
/// the six declared variants.
pub(super) fn classify(input: &str) -> Result<Option<String>, WorldError> {
    if !input.starts_with("frozen-assay-v1") {
        return Ok(None);
    }
    let Some(rest) = input.strip_prefix("frozen-assay-v1\n") else {
        return Err(malformed());
    };
    let Some(delta) = rest.strip_suffix('\n') else {
        return Err(malformed());
    };
    if !DELTAS.contains(&delta) {
        return Err(malformed());
    }
    Ok(Some(delta.to_owned()))
}

/// Projects one declared frozen variant through the semantic-text provider.
///
/// # Errors
/// Returns an error when the header is not a declared variant, the provider
/// cannot project the sealed facts, or the projected sets disagree with the
/// retained oracle.
pub(super) fn project(input: &str) -> Result<super::project::Compared, WorldError> {
    let delta = classify(input)?.ok_or_else(malformed)?;
    let (registry, package, shape, closure) = prepare()?;
    let (changed, revision, before_ids, after_ids) = {
        let engine = ProjectionEngine::new(&registry, &shape, &closure);
        let mut requests = 0u64;
        let mut changed = BTreeSet::new();
        let mut revision = 0u64;
        let mut before_ids = Vec::new();
        let mut after_ids = Vec::new();
        for fact in crate::assay::universe()? {
            let before = crate::assay::baseline_bytes(fact.as_str());
            let after = crate::assay::variant_bytes(&delta, fact.as_str());
            let before_value = crate::assay::project_fact(
                &engine,
                &package,
                &shape,
                &fact,
                &before,
                &mut requests,
            )?;
            let after_value = crate::assay::project_fact(
                &engine,
                &package,
                &shape,
                &fact,
                &after,
                &mut requests,
            )?;
            let before_id = identity(before_value)?;
            let after_id = identity(after_value)?;
            if before_id != after_id {
                changed.insert(fact);
            }
            if crate::assay::order_only_change(&before, &after) {
                revision = 1;
            }
            before_ids.push(before_id);
            after_ids.push(after_id);
        }
        (changed, revision, before_ids, after_ids)
    };
    let changed_names = changed
        .iter()
        .map(|fact| fact.as_str().to_owned())
        .collect::<Vec<_>>();
    let affected_ids = closure.affected(changed.iter().cloned());
    let affected_names = affected_ids
        .iter()
        .map(|conclusion| conclusion.as_str().to_owned())
        .collect::<Vec<_>>();
    let mut explanations = Vec::new();
    for conclusion in &affected_ids {
        for fact in &changed {
            if let Ok(explanation) = closure.explain(conclusion, fact) {
                explanations.push(format!(
                    "{} {}",
                    explanation.conclusion.as_str(),
                    explanation.fact.as_str()
                ));
            }
        }
    }
    let basis = basis_points(closure.conclusions().len(), affected_names.len())?;
    let expected = crate::assay_oracle::expected()
        .iter()
        .find(|row| row.delta == delta)
        .ok_or_else(malformed)?;
    if !agrees(&changed_names, expected.changed)
        || !agrees(&affected_names, expected.affected)
        || revision != expected.revision
        || basis != expected.basis
    {
        return Err(missed());
    }
    let digest = aggregate(&after_ids)?;
    let baseline = aggregate(&before_ids)?;
    let changed_flag = digest != baseline;
    if changed_flag == changed_names.is_empty() {
        return Err(missed());
    }
    Ok(super::project::Compared {
        kind: SEMANTIC_TEXT_KIND.to_owned(),
        digest,
        baseline,
        changed: changed_flag,
        changed_facts: changed_names,
        affected: affected_names,
        explanations,
        revision,
        oracle: retained_oracle_digest(),
        provider_code: super::hex(&package.code.bytes),
        graph_facts: closure.fact_count(),
        graph_conclusions: closure
            .conclusions()
            .map(|conclusion| conclusion.as_str().to_owned())
            .collect(),
        basis,
    })
}

/// Returns the admitted semantic-text package code.
///
/// # Errors
/// Returns an error when that provider cannot be installed.
#[cfg(test)]
pub(super) fn admitted_provider_code() -> Result<String, WorldError> {
    let (_registry, package, _shape, _closure) = prepare()?;
    Ok(super::hex(&package.code.bytes))
}

/// SHA-256 of the retained six-row oracle text.
pub(super) fn retained_oracle_digest() -> String {
    let mut text = String::new();
    for row in crate::assay_oracle::expected() {
        writeln!(
            text,
            "{} basis {} revision {} changed {} affected {}",
            row.delta,
            row.basis,
            row.revision,
            dash(row.changed),
            dash(row.affected)
        )
        .expect("oracle row");
    }
    super::hex(Sha256::digest(text.as_bytes()).as_slice())
}

fn prepare() -> Result<
    (
        ProjectionRegistry,
        PackageIdentity,
        WorldConfigShape,
        FederatedClosure,
    ),
    WorldError,
> {
    let shape_id = crate::provider::content_id(Datum::String("shape/world-config-v1".to_owned()))
        .map_err(|error| WorldError::Qualification(error.to_string()))?;
    let requested = PackageIdentity {
        name: env!("CARGO_PKG_NAME").to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        code: crate::provider::content_id(Datum::String("world/semantic-text-caller".to_owned()))
            .map_err(|error| WorldError::Qualification(error.to_string()))?,
    };
    let mut registry = ProjectionRegistry::new();
    let package = install_semantic_text_provider(&mut registry, shape_id.clone(), requested)
        .map_err(|error| WorldError::Qualification(error.to_string()))?;
    let shape = WorldConfigShape { id: shape_id };
    let closure = crate::assay::seal_subject(None)?;
    Ok((registry, package, shape, closure))
}

fn aggregate(ids: &[ContentId]) -> Result<ContentId, WorldError> {
    identity(Datum::Vector(
        ids.iter()
            .map(|id| Datum::String(super::hex(&id.bytes)))
            .collect(),
    ))
}

fn identity(value: Datum) -> Result<ContentId, WorldError> {
    value
        .content_id()
        .map_err(|error| WorldError::Qualification(error.to_string()))
}

fn basis_points(denominator: usize, affected: usize) -> Result<u16, WorldError> {
    if denominator == 0 || affected > denominator {
        return Err(missed());
    }
    u16::try_from((denominator - affected) * 10_000 / denominator).map_err(|_| missed())
}

fn agrees(got: &[String], expected: &[&str]) -> bool {
    got.len() == expected.len() && got.iter().zip(expected).all(|(left, right)| left == right)
}

fn dash(values: &[&str]) -> String {
    if values.is_empty() {
        "-".to_owned()
    } else {
        values.join(" ")
    }
}

fn malformed() -> WorldError {
    WorldError::Qualification("frozen header is not a declared variant".to_owned())
}

fn missed() -> WorldError {
    WorldError::Qualification("frozen projection missed the retained oracle".to_owned())
}
