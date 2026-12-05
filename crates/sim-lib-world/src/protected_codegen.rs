// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Code generation of one protected dispatch from the provider source.
//!
//! The generator slices the qualified Shape out of the provider source and
//! emits a dispatch program. The program is not a copy of that source. The
//! performer executes the program to recover the Shape and the bound input.

use super::WorldError;

const INPUT_BUDGET: usize = 65_536;
const HEADER: &str = "sim-generated-dispatch-v1\n";
const CONSTRUCTOR: &str = "constructor fn config()\n";

pub(crate) struct Generated {
    pub(crate) body: Vec<u8>,
    pub(crate) export: String,
}

/// Slices the provider source and emits the dispatch for `input`.
///
/// # Errors
/// Returns an error when the source has no qualified Shape or no config
/// constructor.
pub(crate) fn generate(input: &str) -> Result<Generated, WorldError> {
    let (namespace, name) = slice_shape(super::provider_source())?;
    let shape = format!("{namespace}/{name}");
    let mut body = Vec::new();
    body.extend_from_slice(HEADER.as_bytes());
    body.extend_from_slice(format!("shape {shape}\n").as_bytes());
    body.extend_from_slice(CONSTRUCTOR.as_bytes());
    body.extend_from_slice(format!("bind {}\n", input.len()).as_bytes());
    body.extend_from_slice(input.as_bytes());
    body.push(b'\n');
    Ok(Generated {
        body,
        export: format!("project {shape}\n"),
    })
}

/// Packages the generated dispatch, the input, and the export line.
///
/// # Errors
/// Returns an error when the input is empty, over the budget, or the provider
/// source cannot be sliced into a dispatch.
pub(crate) fn component_image(input: &str) -> Result<Vec<u8>, WorldError> {
    if input.is_empty() {
        return Err(WorldError::Qualification("missing-input".to_owned()));
    }
    if input.len() > INPUT_BUDGET {
        return Err(WorldError::Qualification(
            "input budget exceeded".to_owned(),
        ));
    }
    let generated = generate(input)?;
    let mut image = Vec::new();
    image.extend_from_slice(b"sim-protected-component-v1\n");
    write_section(&mut image, "generated", &generated.body);
    write_section(&mut image, "input", input.as_bytes());
    write_section(&mut image, "export", generated.export.as_bytes());
    Ok(image)
}

/// Executes one generated dispatch.
///
/// The result is the Shape token and the input the program binds.
///
/// # Errors
/// Returns an error when the bytes are not a generated dispatch.
pub(crate) fn execute(body: &[u8]) -> Result<(String, String), WorldError> {
    let text = std::str::from_utf8(body).map_err(|_| refused())?;
    let rest = text.strip_prefix(HEADER).ok_or_else(refused)?;
    let rest = rest.strip_prefix("shape ").ok_or_else(refused)?;
    let (shape, rest) = rest.split_once('\n').ok_or_else(refused)?;
    if shape.is_empty() || shape.contains(' ') {
        return Err(refused());
    }
    let rest = rest.strip_prefix(CONSTRUCTOR).ok_or_else(refused)?;
    let rest = rest.strip_prefix("bind ").ok_or_else(refused)?;
    let (len_text, rest) = rest.split_once('\n').ok_or_else(refused)?;
    let len: usize = len_text.parse().map_err(|_| refused())?;
    if rest.len() != len.saturating_add(1) || !rest.ends_with('\n') {
        return Err(refused());
    }
    Ok((shape.to_owned(), rest[..len].to_owned()))
}

fn slice_shape(source: &str) -> Result<(String, String), WorldError> {
    let marker = "Symbol::qualified(\"";
    let rest = source
        .split_once(marker)
        .map(|(_, rest)| rest)
        .ok_or_else(|| {
            WorldError::Qualification("provider source cannot generate a component".to_owned())
        })?;
    let (namespace, rest) = cut_quoted(rest)?;
    let rest = rest.strip_prefix("\", \"").ok_or_else(|| {
        WorldError::Qualification("provider source cannot generate a component".to_owned())
    })?;
    let (name, _) = cut_quoted(rest)?;
    if namespace.is_empty()
        || name.is_empty()
        || namespace.contains('/')
        || name.contains('/')
        || !source.contains("fn config(")
    {
        return Err(WorldError::Qualification(
            "provider source cannot generate a component".to_owned(),
        ));
    }
    Ok((namespace, name))
}

fn cut_quoted(text: &str) -> Result<(String, &str), WorldError> {
    let end = text.find('"').ok_or_else(|| {
        WorldError::Qualification("provider source cannot generate a component".to_owned())
    })?;
    if end == 0 {
        return Err(WorldError::Qualification(
            "provider source cannot generate a component".to_owned(),
        ));
    }
    Ok((text[..end].to_owned(), &text[end..]))
}

fn write_section(image: &mut Vec<u8>, name: &str, body: &[u8]) {
    image.extend_from_slice(name.as_bytes());
    image.push(b'\n');
    image.extend_from_slice(body.len().to_string().as_bytes());
    image.push(b'\n');
    image.extend_from_slice(body);
    image.push(b'\n');
}

fn refused() -> WorldError {
    WorldError::Qualification("generated dispatch is not executable".to_owned())
}
