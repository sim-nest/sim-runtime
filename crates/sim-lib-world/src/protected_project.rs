// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Dispatch of one installed protected export.
//!
//! The performer executes the generated dispatch, then resolves the export
//! line for `world/config-v1`. That resolution authenticates the Shape,
//! selects the admitted provider, and projects the bound input. Changed
//! facts propagate through the retained closure. The resulting digest is
//! the only receipt that authorizes closure.

use sim_incremental_core::projection::{ConfigShapeVerifier, FactId, ProjectionKindRef};
use sim_kernel::{ContentId, Datum};

use super::super::{SOURCE_FACT, WorldError, WorldProduct};
use crate::provider::{WorldConfigShape, config, config_symbol, content_id};

#[derive(Clone)]
pub(crate) struct Compared {
    pub(crate) kind: String,
    pub(crate) digest: ContentId,
    pub(crate) baseline: ContentId,
    pub(crate) changed: bool,
    pub(crate) changed_facts: Vec<String>,
    pub(crate) affected: Vec<String>,
    pub(crate) explanations: Vec<String>,
    pub(crate) revision: u64,
    pub(crate) oracle: String,
    pub(crate) provider_code: String,
    pub(crate) graph_facts: usize,
    pub(crate) graph_conclusions: Vec<String>,
    pub(crate) basis: u16,
}

/// Resolves an export to the authenticated config Shape.
///
/// # Errors
/// Returns an error when the export is not the exact project dispatch of
/// `world/config-v1`, or the Shape verifier refuses that config.
pub(crate) fn resolve_export(export: &str) -> Result<String, WorldError> {
    let Some(rest) = export.strip_prefix("project ") else {
        return Err(WorldError::Qualification(
            "issuer refused the shape export".to_owned(),
        ));
    };
    let Some(shape) = rest.strip_suffix('\n') else {
        return Err(WorldError::Qualification(
            "issuer refused the shape export".to_owned(),
        ));
    };
    if shape != config_symbol().as_qualified_str() {
        return Err(WorldError::Qualification(
            "issuer refused the shape export".to_owned(),
        ));
    }
    let shape_id = content_id(Datum::String("shape/world-config-v1".to_owned()))?;
    WorldConfigShape {
        id: shape_id.clone(),
    }
    .verify(&shape_id, &config())
    .map_err(WorldError::Qualification)?;
    Ok(shape.to_owned())
}

/// Projects the stored image through the provider the export resolved.
///
/// # Errors
/// Returns an error when the image, the export, or the admitted provider
/// cannot project the stored input.
pub(crate) fn project_installed(
    product: &WorldProduct,
    image: &[u8],
) -> Result<Compared, WorldError> {
    let qualified = super::issue::qualify(image)?;
    let (shape, input) = super::codegen::execute(&qualified.generated)?;
    if shape != qualified.export_shape {
        return Err(WorldError::Qualification(
            "generated dispatch missed the export".to_owned(),
        ));
    }
    if input != qualified.input {
        return Err(WorldError::Qualification(
            "generated dispatch missed the input".to_owned(),
        ));
    }
    let kind = provider_kind(product, &shape)?;
    if super::frozen::classify(&input)?.is_some() {
        return super::frozen::project(&input);
    }
    let before = project_one(product, &kind, &shape, super::PREVIOUS_OBSERVATION)?;
    let after = project_one(product, &kind, &shape, &input)?;
    let changed = before.result.digest != after.result.digest;
    let changed_ids: Vec<FactId> = if changed {
        after
            .result
            .mediated_access
            .accessed
            .iter()
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    let affected_ids = product.state.closure.affected(changed_ids.iter().cloned());
    let mut explanations = Vec::new();
    for conclusion in &affected_ids {
        for fact in &changed_ids {
            if let Ok(explanation) = product.state.closure.explain(conclusion, fact) {
                explanations.push(format!(
                    "{} {}",
                    explanation.conclusion.as_str(),
                    explanation.fact.as_str()
                ));
            }
        }
    }
    Ok(Compared {
        kind,
        digest: after.result.digest.0,
        baseline: before.result.digest.0,
        changed,
        changed_facts: changed_ids
            .iter()
            .map(|fact| fact.as_str().to_owned())
            .collect(),
        affected: affected_ids
            .iter()
            .map(|conclusion| conclusion.as_str().to_owned())
            .collect(),
        explanations,
        revision: 0,
        oracle: String::new(),
        provider_code: String::new(),
        graph_facts: 0,
        graph_conclusions: Vec::new(),
        basis: 0,
    })
}

/// Identifies the M5 artifact produced by executing one generated component.
///
/// # Errors
/// Returns an error when the artifact datum has no content identity.
pub(crate) fn m5_artifact(
    component: &ContentId,
    digest: &ContentId,
) -> Result<ContentId, WorldError> {
    super::identify(super::node(
        "m5-artifact-v1",
        vec![
            ("component", Datum::String(super::hex(&component.bytes))),
            ("digest", Datum::String(super::hex(&digest.bytes))),
        ],
    ))
}

/// Returns the installed projection when `raw` is that projection's digest.
pub(crate) fn accepted_projection(
    product: &WorldProduct,
    raw: &Datum,
    credential: &str,
) -> Option<Compared> {
    let Datum::String(text) = raw else {
        return None;
    };
    let compared = projection_witness(product, credential)?;
    let digest = super::hex(&compared.digest.bytes);
    if text != &digest {
        return None;
    }
    Some(compared)
}

fn projection_witness(product: &WorldProduct, credential: &str) -> Option<Compared> {
    let image = super::issue::load_image(credential)?;
    project_installed(product, &image).ok()
}

fn provider_kind(product: &WorldProduct, shape: &str) -> Result<String, WorldError> {
    if shape != config_symbol().as_qualified_str() {
        return Err(WorldError::Qualification(
            "installed export missed the authenticated shape".to_owned(),
        ));
    }
    let shape_id = content_id(Datum::String("shape/world-config-v1".to_owned()))?;
    if product.state.shape.id != shape_id {
        return Err(WorldError::Qualification(
            "installed export missed the authenticated shape".to_owned(),
        ));
    }
    product
        .state
        .shape
        .verify(&product.state.shape.id, &config())
        .map_err(WorldError::Qualification)?;
    let kind = product
        .state
        .pairs
        .iter()
        .find(|(_, fact)| fact == SOURCE_FACT)
        .map(|(kind, _)| kind.clone())
        .ok_or_else(|| WorldError::Qualification("installed export has no provider".to_owned()))?;
    let kind_ref = ProjectionKindRef::new(&kind)
        .map_err(|error| WorldError::Qualification(error.to_string()))?;
    let (_identity, provider) =
        product.state.registry.get(&kind_ref).ok_or_else(|| {
            WorldError::Qualification("installed export has no provider".to_owned())
        })?;
    if provider.config_shape() != &product.state.shape.id {
        return Err(WorldError::Qualification(
            "installed export missed the provider shape".to_owned(),
        ));
    }
    Ok(kind)
}

fn project_one(
    product: &WorldProduct,
    kind: &str,
    shape: &str,
    input: &str,
) -> Result<super::super::WorldProjection, WorldError> {
    product.project(kind, SOURCE_FACT, observation(shape, input), None)
}

fn observation(shape: &str, input: &str) -> Datum {
    super::node(
        "installed-observation-v1",
        vec![
            ("export", Datum::String(format!("project {shape}"))),
            ("input", Datum::String(input.to_owned())),
        ],
    )
}
