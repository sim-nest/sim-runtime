// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `sim prove complete` reads one evidence document and calls the owner.
//!
//! The occurrence is a field of that document. The command does not take
//! it as a separate argument. Claim 8's line is the record the stage owner
//! retained for that occurrence. A stage line written in the document does
//! not replace that record. Support edges are read and reported, and they
//! do not decide claim 8. `derive_completion` stays pure. This command
//! selects the retained line and `complete_native` attaches the cleanup hold.

use std::time::Duration;

use sim_kernel::{Datum, Symbol};

use super::stage_evidence;
use crate::WorldError;
use crate::completion::{
    CheckerCatalog, CompletionGap, CompletionSeal, EvidenceCatalog, EvidenceSetId, LinuxBoundary,
    RebuiltExecution, SealDomain, SelectedRoadmap, SelectedRoadmapId, WorldSealId,
};

const HEADER: &str = "sim-world-completion-evidence-v1";

struct Document {
    occurrence: String,
    stage: Option<String>,
    edges: Vec<(u8, u8)>,
    log: Option<String>,
}

/// Reads `document` and returns the completion owner's result.
///
/// # Errors
/// Returns an error when the document is not the completion evidence header
/// or omits the occurrence.
pub(super) fn complete_from(document: &str) -> Result<Datum, WorldError> {
    let document = parse(document)?;
    let Some(stage) = selected_stage(&document) else {
        return Ok(report(
            &document,
            Err(vec![CompletionGap {
                claim: 8,
                reason: "support-missing".to_owned(),
            }]),
        ));
    };
    let fresh = match &document.log {
        Some(log) => crate::completion::native_bundle_from_log(log)
            .map_err(|_| WorldError::Qualification("usage".to_owned()))?,
        None => Datum::Nil,
    };
    let world = WorldSealId {
        value: document.occurrence.clone(),
    };
    let roadmap = SelectedRoadmapId {
        value: "LINUX_CAPSULE_3".to_owned(),
    };
    let selected = SelectedRoadmap {
        id: roadmap.clone(),
        final_world: world.clone(),
        human_selection: String::new(),
        begin_authority: String::new(),
        source_digest: String::new(),
        sibling_dependency: None,
    };
    let state = RebuiltExecution {
        final_world: world.clone(),
        replay_digest: String::new(),
        frontier: Vec::new(),
        continuation: None,
        second_pass_work: 0,
        leases: Vec::new(),
        uncertain_effects: Vec::new(),
        artifacts: Vec::new(),
    };
    let evidence = EvidenceCatalog {
        id: EvidenceSetId {
            value: document.occurrence.clone(),
        },
        roadmap,
        final_world: world,
        source_digest: String::new(),
        replay_digest: String::new(),
        admissions: Vec::new(),
        fresh,
        releases: Vec::new(),
        linux: LinuxBoundary::Native,
        model_provider_credential: false,
        stages: None,
        cleanup: None,
        stage_evidence: Some(stage),
    };
    let derived = super::ProveCommandLib::complete_native(
        &selected,
        &state,
        &evidence,
        &CheckerCatalog::without_evidence(),
        &[],
        None,
        Duration::ZERO,
    );
    Ok(report(&document, derived))
}

fn parse(document: &str) -> Result<Document, WorldError> {
    let mut lines = document.lines();
    if lines.next().unwrap_or("").trim() != HEADER {
        return Err(usage());
    }
    let mut occurrence = None;
    let mut stage = None;
    let mut edges = Vec::new();
    let mut log = None;
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(token) = line.strip_prefix("occurrence ") {
            if occurrence.is_some() || !stage_evidence::is_token(token) {
                return Err(usage());
            }
            occurrence = Some(token.to_owned());
        } else if let Some(text) = line.strip_prefix("stage-evidence ") {
            if stage.is_some() || text.is_empty() || text.contains('\n') {
                return Err(usage());
            }
            stage = Some(text.to_owned());
        } else if let Some(pair) = line.strip_prefix("edge ") {
            edges.push(edge(pair)?);
        } else if let Some(text) = line.strip_prefix("log ") {
            if log.is_some() || text.is_empty() {
                return Err(usage());
            }
            log = Some(text.to_owned());
        } else {
            return Err(usage());
        }
    }
    let Some(occurrence) = occurrence else {
        return Err(usage());
    };
    edges.sort_unstable();
    Ok(Document {
        occurrence,
        stage,
        edges,
        log,
    })
}

fn selected_stage(document: &Document) -> Option<String> {
    let held = stage_evidence::retained(&document.occurrence)?;
    if !stage_evidence::admitted_for(&held, &document.occurrence) {
        return None;
    }
    match &document.stage {
        Some(supplied) if supplied != &held => None,
        Some(_) | None => Some(held),
    }
}

fn edge(pair: &str) -> Result<(u8, u8), WorldError> {
    let mut parts = pair.split_whitespace();
    let from = parts.next().and_then(|value| value.parse::<u8>().ok());
    let to = parts.next().and_then(|value| value.parse::<u8>().ok());
    if parts.next().is_some() {
        return Err(usage());
    }
    let (Some(from), Some(to)) = (from, to) else {
        return Err(usage());
    };
    if !(1..=25).contains(&from) || !(1..=25).contains(&to) || from == to {
        return Err(usage());
    }
    Ok((from, to))
}

fn usage() -> WorldError {
    WorldError::Qualification("usage".to_owned())
}

fn report(document: &Document, derived: Result<CompletionSeal, Vec<CompletionGap>>) -> Datum {
    let (domain, missing) = match derived {
        Ok(seal) => {
            let domain = match seal.domain {
                SealDomain::LinuxNative => "LinuxNative",
                SealDomain::PortableClosed => "PortableClosed",
            };
            (domain, String::new())
        }
        Err(gaps) => {
            let missing = gaps
                .iter()
                .map(|gap| format!("claim {} {}", gap.claim, gap.reason))
                .collect::<Vec<_>>()
                .join("\n");
            ("", missing)
        }
    };
    let edges = document
        .edges
        .iter()
        .map(|(from, to)| format!("{from}-{to}"))
        .collect::<Vec<_>>()
        .join(" ");
    node(
        "completion-return-v1",
        vec![
            ("domain", text(domain)),
            ("edges", text(&edges)),
            ("missing", text(&missing)),
            ("occurrence", text(&document.occurrence)),
        ],
    )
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

fn text(value: &str) -> Datum {
    Datum::String(value.to_owned())
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    use super::super::ProveCommandLib;
    use super::super::stage_evidence;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    fn document(occurrence: &str, stage: Option<&str>) -> String {
        let mut text = format!("sim-world-completion-evidence-v1\noccurrence {occurrence}\n");
        if let Some(stage) = stage {
            text.push_str(&format!("stage-evidence {stage}\n"));
        }
        text.push_str("edge 4 5\nedge 1 2\nlog WORLD_VERSION 1\n");
        text
    }

    fn field(value: &Datum, name: &str) -> String {
        let Datum::Node { tag, fields } = value else {
            panic!("not a node");
        };
        assert_eq!(tag.as_qualified_str(), "world/completion-return-v1");
        for (field, inner) in fields {
            if field.to_string() == name {
                let Datum::String(text) = inner else {
                    panic!("{name} is not text");
                };
                return text.clone();
            }
        }
        panic!("missing {name}");
    }

    #[test]
    fn complete_evidence_requires_the_document() {
        let missing = ProveCommandLib::new()
            .run(&argv(&["prove", "complete"]))
            .expect_err("missing evidence");
        assert!(missing.to_string().contains("occurrence"));
        let view = ProveCommandLib::new()
            .run(&argv(&["prove", "complete", "sim-world-proof-view-v1"]))
            .expect_err("view");
        assert!(view.to_string().contains("usage"));
    }

    #[test]
    fn complete_evidence_carries_claim_8_and_names_the_open_support() {
        // Prediction, written before the run.
        // 1. The command reads occurrence pine-glow-9 from the document.
        // 2. The stage owner retains the assay line. The document does not
        //    carry that line. Claim 8 is carried. Support 6 stays open
        //    because this document has no stage bond. The edges stay 1-2
        //    and 4-5.
        // 3. A document that writes the assay line, while nothing is
        //    retained, identifies claim 8 as support-missing.
        // 4. A retained diagnostic line, and a document that writes
        //    diagnostic-line over a retained assay line, each identify
        //    claim 8 as support-missing.
        stage_evidence::forget("pine-glow-9");
        let genuine_stage = stage_evidence::line("pine-glow-9");
        let substituted = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "complete",
                &document("pine-glow-9", Some(&genuine_stage)),
            ]))
            .expect("substituted");
        assert_eq!(field(&substituted, "missing"), "claim 8 support-missing");
        stage_evidence::retain("pine-glow-9", &genuine_stage);
        let genuine = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "complete",
                &document("pine-glow-9", None),
            ]))
            .expect("genuine");
        let diagnostic = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "complete",
                &document("pine-glow-9", Some("diagnostic-line")),
            ]))
            .expect("diagnostic");
        let occurrence = field(&genuine, "occurrence");
        let edges = field(&genuine, "edges");
        let missing = field(&genuine, "missing");
        assert_eq!(occurrence, "pine-glow-9");
        assert_eq!(edges, "1-2 4-5");
        assert_eq!(field(&genuine, "domain"), "");
        assert!(missing.lines().any(|line| line == "claim 6 support-6"));
        assert!(missing.lines().all(|line| !line.starts_with("claim 8 ")));
        assert_eq!(field(&diagnostic, "occurrence"), occurrence);
        assert_eq!(field(&diagnostic, "edges"), edges);
        assert_eq!(field(&diagnostic, "domain"), "");
        assert_eq!(field(&diagnostic, "missing"), "claim 8 support-missing");
        stage_evidence::retain("pine-glow-9", "diagnostic-line");
        let held_diagnostic = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "complete",
                &document("pine-glow-9", None),
            ]))
            .expect("held diagnostic");
        assert_eq!(
            field(&held_diagnostic, "missing"),
            "claim 8 support-missing"
        );
        let skipped = genuine_stage.replace("oracle-reviewed", "oracle-skipped");
        stage_evidence::retain("pine-glow-9", &skipped);
        let mutated = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "complete",
                &document("pine-glow-9", None),
            ]))
            .expect("mutated");
        assert_eq!(field(&mutated, "occurrence"), occurrence);
        assert_eq!(field(&mutated, "edges"), edges);
        assert_eq!(field(&mutated, "missing"), "claim 8 support-missing");
        stage_evidence::forget("pine-glow-9");
        println!(
            "CANDIDATE_BIN {}",
            std::env::current_exe().expect("exe").display()
        );
        println!("CANDIDATE_ARGV prove complete <sim-world-completion-evidence-v1>");
        println!("CANDIDATE_OCCURRENCE {occurrence}");
        println!("CANDIDATE_EDGES {edges}");
        println!("CANDIDATE_GENUINE_DOMAIN {}", field(&genuine, "domain"));
        println!("CANDIDATE_GENUINE_MISSING {missing}");
        println!(
            "CANDIDATE_DIAGNOSTIC_MISSING {}",
            field(&diagnostic, "missing")
        );
    }
}
