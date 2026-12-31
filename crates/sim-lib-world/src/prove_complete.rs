// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `sim prove complete` reads one evidence document and calls the owner.
//!
//! One succession block is both the log and the occurrence. The occurrence
//! is the SHA-256 of that block. The stage owner bonds the digest of the
//! durable succession log. A reconstructed block is a different occurrence
//! and does not carry claim 8. An occurrence field or a log field is
//! refused. Claim 8's line is admitted only when the stage owner recorded
//! a stage-one bond for that occurrence. A stage line written in the
//! document does not replace that bond. Support edges are read and
//! reported, and they do not decide claim 8. `derive_completion` stays
//! pure. This command selects the recorded line and reopens the retained
//! cleanup intervals for that occurrence through the cleanup owner.
//! An absent, short, or mismatched record stays an open support. A
//! reopened file does not clear support 9. The two replay inputs are the
//! fresh command's recovered token and the change sentence that token
//! was checked against. They stay empty when those fields are missing,
//! disagree, or are the same string. The artifact list comes from the
//! land command's second file read on this succession. The release list
//! stays empty unless this process hashes the installer extract beside
//! the running binary. That extract is `registry/src` beside the prefix
//! that contains `bin`, or `cargo-home/registry/src` beside the install
//! root. The archive matches the extract. A sparse-index file beside
//! the extract does not mark the crate published. A retained
//! `registry-binding` file at the install prefix, or at the install root
//! beside `cargo-home`, sets `registry_published` only when a fresh
//! crates.io observation returns its checksum and that checksum is the
//! verified archive. The release-install command writes that file from
//! the registry observation. A file written from the local archive stays
//! unpublished. The hash is not the
//! digest of the compiled package line. The
//! compile-time crate directory is not that extract. A binary outside
//! `bin` supplies nothing. Rows in the document do not set that
//! obligation. Authority transfers come from the installed transfer owner
//! for the same succession, landed artifact and stage proofs. Claim 25
//! reads the stage proof recorded for this occurrence and the succession
//! begin. It does not write that proof. A missing stage proof leaves
//! claim 25 unproved.

use sha2::{Digest, Sha256};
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
    log: String,
}

/// Reads `document` and returns the completion owner's result.
///
/// # Errors
/// Returns an error when the document is not the completion evidence header
/// or omits the succession block.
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
    let mut fresh = crate::completion::native_bundle_from_log(&document.log)
        .map_err(|_| WorldError::Qualification("usage".to_owned()))?;
    let stages = reopen_stages(&document, &mut fresh);
    let succession_differs =
        crate::stage_one::read_succession().as_deref() != Some(document.log.as_str());
    if succession_differs {
        clear_submitted_rows(&mut fresh, &["land", "journal", "replay"]);
    }
    let bound = super::prove_selection::bind(&fresh, &document.occurrence);
    let (human_selection, begin_authority, source_digest, admissions, checks) = match bound {
        Some(bound) => (
            bound.selection,
            bound.begin,
            bound.digest,
            bound.admissions,
            bound.checks,
        ),
        None => (
            String::new(),
            String::new(),
            String::new(),
            Vec::new(),
            CheckerCatalog::without_evidence(),
        ),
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
        human_selection,
        begin_authority,
        source_digest: source_digest.clone(),
        sibling_dependency: None,
    };
    let (recovered, compared) = crate::completion::replay_inputs(&fresh).unwrap_or_default();
    let state = RebuiltExecution {
        final_world: world.clone(),
        replay_digest: recovered,
        frontier: Vec::new(),
        continuation: None,
        second_pass_work: 0,
        leases: Vec::new(),
        uncertain_effects: Vec::new(),
        artifacts: {
            let refused = crate::completion::land_artifacts(&fresh);
            if refused.is_empty() {
                crate::completion::artifacts_for_occurrence(&document.occurrence)
            } else {
                Vec::new()
            }
        },
    };
    if succession_differs {
        clear_submitted_rows(&mut fresh, &["deliver"]);
    }
    let evidence = EvidenceCatalog {
        id: EvidenceSetId {
            value: document.occurrence.clone(),
        },
        roadmap,
        final_world: world,
        source_digest,
        replay_digest: compared,
        admissions,
        fresh,
        releases: if crate::completion::installed_releases(&document.log).is_empty() {
            crate::completion::installer_publication()
        } else {
            Vec::new()
        },
        linux: LinuxBoundary::Native,
        model_provider_credential: false,
        stages,
        cleanup: crate::completion::cleanup_for(&document.occurrence),
        stage_evidence: Some(stage),
    };
    let derived = crate::completion::complete_retained(&selected, &state, &evidence, &checks);
    Ok(report(&document, derived))
}

fn clear_submitted_rows(bundle: &mut Datum, names: &[&str]) {
    let Datum::Node { fields, .. } = bundle else {
        return;
    };
    for (key, value) in fields {
        if names.contains(&key.as_qualified_str().as_str()) {
            *value = Datum::Vector(Vec::new());
        }
    }
}

/// Stages run after the succession closes. Their results belong to the digest
/// of the original bytes. Appending them to the live log would change it.
/// Keep every submitted row so contradictory observations still reach the checker.
fn reopen_stages(
    document: &Document,
    bundle: &mut Datum,
) -> Option<crate::completion::NativeStageProof> {
    let (stage, cold) = crate::completion::NativeStageProof::observations_for(&document.occurrence);
    if crate::stage_one::read_succession().as_deref() == Some(document.log.as_str())
        && let Datum::Node { fields, .. } = bundle
    {
        for (key, value) in fields {
            let Datum::Vector(rows) = value else { continue };
            let observation = match key.as_qualified_str().as_str() {
                "stage-one" => stage.as_ref().map(|seen| {
                    super::prove_stage::stage_one_record(&document.occurrence, &seen.stage)
                }),
                "cold-stage" => cold.as_ref().map(|seen| {
                    super::prove_stage::cold_stage_record(&document.occurrence, &seen.stage)
                }),
                _ => None,
            };
            if let Some(record) = observation
                && !rows.contains(&record)
            {
                rows.push(record);
            }
        }
    }
    Some(crate::completion::NativeStageProof {
        stage_one: stage?,
        cold: cold?,
    })
}

fn parse(document: &str) -> Result<Document, WorldError> {
    let mut lines = document.lines();
    if lines.next().unwrap_or("").trim() != HEADER {
        return Err(usage());
    }
    let mut stage = None;
    let mut edges = Vec::new();
    let mut body: Option<Vec<String>> = None;
    let mut open = false;
    for line in lines {
        if open {
            if line == "." {
                open = false;
                continue;
            }
            let Some(rows) = body.as_mut() else {
                return Err(usage());
            };
            rows.push(line.to_owned());
            continue;
        }
        let field = line.trim();
        if field.is_empty() {
            continue;
        }
        if field == "succession" {
            if body.is_some() {
                return Err(usage());
            }
            body = Some(Vec::new());
            open = true;
            continue;
        }
        if field.starts_with("occurrence ") || field.starts_with("log ") {
            return Err(usage());
        }
        if let Some(text) = field.strip_prefix("stage-evidence ") {
            if stage.is_some() || text.is_empty() {
                return Err(usage());
            }
            stage = Some(text.to_owned());
        } else if let Some(pair) = field.strip_prefix("edge ") {
            edges.push(edge(pair)?);
        } else {
            return Err(usage());
        }
    }
    if open {
        return Err(usage());
    }
    let Some(rows) = body else {
        return Err(usage());
    };
    edges.sort_unstable();
    let log = format!("{}\n", rows.join("\n"));
    let occurrence = succession_id(&log);
    if !stage_evidence::is_token(&occurrence) {
        return Err(usage());
    }
    Ok(Document {
        occurrence,
        stage,
        edges,
        log,
    })
}

fn succession_id(log: &str) -> String {
    hex(Sha256::digest(log.as_bytes()).as_slice())
}

fn selected_stage(document: &Document) -> Option<String> {
    if !crate::stage_one::owner_recorded(&document.occurrence) {
        return None;
    }
    let held = stage_evidence::line(&document.occurrence);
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

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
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
    #[path = "prove_complete_r57_tests.rs"]
    mod r57;

    #[path = "prove_complete_r57_positive_tests.rs"]
    mod r57_positive;

    use sim_kernel::Datum;

    use super::super::ProveCommandLib;
    use super::super::stage_evidence;
    use super::succession_id;

    const RECONSTRUCTED_LOG: &str =
        "CHANGE_TEXT pine-glow-9 bramble cedar/lane observed amber\nWORLD_VERSION 1\n";
    const FIXTURE_LOG: &str = "WORLD_VERSION 1\n";
    /// SHA-256 of the durable pine-glow-9 succession log.
    const DURABLE_SUBJECT: &str =
        "65fb2dad6080dfc4af5dc74642e166313f637be4422c14d0f3aaf62022a026f7";

    fn durable_log() -> Option<String> {
        let path = std::env::var_os("LC11_SUCCESSION_LOG")?;
        let bytes = std::fs::read(path).expect("read succession log");
        let text = String::from_utf8(bytes).expect("succession log is utf-8");
        assert_eq!(succession_id(&text), DURABLE_SUBJECT);
        Some(text)
    }

    struct ClearRoot;

    impl Drop for ClearRoot {
        fn drop(&mut self) {
            crate::stage_one::set_stage_observation_root(None);
        }
    }

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    fn document(log: &str, stage: Option<&str>) -> String {
        let mut text = String::from("sim-world-completion-evidence-v1\nsuccession\n");
        text.push_str(log);
        text.push('.');
        text.push('\n');
        if let Some(stage) = stage {
            text.push_str("stage-evidence ");
            text.push_str(stage);
            text.push('\n');
        }
        text.push_str("edge 4 5\nedge 1 2\n");
        text
    }

    fn independent() -> String {
        "sim-world-completion-evidence-v1\noccurrence pine-glow-9\nedge 4 5\nedge 1 2\nlog WORLD_VERSION 1\n"
            .to_owned()
    }

    fn run(document: &str) -> Datum {
        ProveCommandLib::new()
            .run(&argv(&["prove", "complete", document]))
            .expect("complete")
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
        let split = ProveCommandLib::new()
            .run(&argv(&["prove", "complete", &independent()]))
            .expect_err("independent fields");
        assert!(split.to_string().contains("usage"));
    }

    fn fresh_process(root: &std::path::Path) {
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(root.to_path_buf()));
        let reconstructed = run(&document(RECONSTRUCTED_LOG, None));
        let diagnostic = run(&document(RECONSTRUCTED_LOG, Some("diagnostic-line")));
        let fixture = run(&document(FIXTURE_LOG, None));
        assert_ne!(succession_id(RECONSTRUCTED_LOG), DURABLE_SUBJECT);
        assert_eq!(field(&reconstructed, "missing"), "claim 8 support-missing");
        assert_eq!(field(&diagnostic, "missing"), "claim 8 support-missing");
        assert_eq!(field(&fixture, "missing"), "claim 8 support-missing");
        println!("FRESH_RECON_MISSING {}", field(&reconstructed, "missing"));
        if let Some(log) = durable_log() {
            let durable = run(&document(&log, None));
            let missing = field(&durable, "missing");
            let carried = !missing.lines().any(|line| line.starts_with("claim 8 "));
            assert_eq!(field(&durable, "occurrence"), DURABLE_SUBJECT);
            assert!(carried);
            println!("FRESH_DURABLE_CLAIM_8 {}", u8::from(!carried));
            println!("FRESH_DURABLE_DOMAIN {}", field(&durable, "domain"));
            println!("FRESH_DURABLE_MISSING {}", missing.replace('\n', " "));
        }
        println!(
            "FRESH_DIAGNOSTIC {}",
            field(&diagnostic, "missing").replace('\n', " ")
        );
        println!(
            "FRESH_FIXTURE {}",
            field(&fixture, "missing").replace('\n', " ")
        );
    }

    #[test]
    fn complete_evidence_carries_claim_8_and_names_the_open_support() {
        if std::env::var_os("LC11_BOND_CHILD").is_some() {
            let root = std::env::var("LC11_BOND_ROOT").expect("bond root");
            fresh_process(std::path::Path::new(&root));
            return;
        }
        // Prediction, written before the run.
        // The stage owner bonds the durable succession subject. A
        // reconstructed block is a different occurrence, so claim 8 stays
        // support-missing for that block, for diagnostic-line, and for
        // WORLD_VERSION 1 alone. Independent occurrence and log fields are
        // usage. A second process reads the bond and does not call
        // execute_for. Claim 8 is carried only for the durable log bytes.
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        let before = run(&document(RECONSTRUCTED_LOG, None));
        assert_ne!(field(&before, "occurrence"), DURABLE_SUBJECT);
        assert_eq!(field(&before, "missing"), "claim 8 support-missing");
        let held = stage_evidence::line(DURABLE_SUBJECT);
        let supplied = run(&document(RECONSTRUCTED_LOG, Some(&held)));
        assert_eq!(field(&supplied, "missing"), "claim 8 support-missing");
        crate::stage_one::execute_for(DURABLE_SUBJECT).expect("stage owner");
        let exe = std::env::current_exe().expect("exe");
        let child = std::process::Command::new(&exe)
            .env("LC11_BOND_CHILD", "1")
            .env("LC11_BOND_ROOT", &root)
            .arg("--exact")
            .arg(
                "prove_command::prove_complete::tests::complete_evidence_carries_claim_8_and_names_the_open_support",
            )
            .arg("--nocapture")
            .output()
            .expect("fresh process");
        let child_out = String::from_utf8_lossy(&child.stdout);
        let child_err = String::from_utf8_lossy(&child.stderr);
        assert!(
            child.status.success(),
            "fresh process status {}\n{child_out}\n{child_err}",
            child.status
        );
        assert!(child_out.contains("FRESH_RECON_MISSING claim 8 support-missing"));
        assert!(child_out.contains("FRESH_DIAGNOSTIC claim 8 support-missing"));
        assert!(child_out.contains("FRESH_FIXTURE claim 8 support-missing"));
        let durable = durable_log();
        if durable.is_some() {
            assert!(child_out.contains("FRESH_DURABLE_CLAIM_8 0"));
        }
        println!("FRESH_CHILD_OK");
        let refused = ProveCommandLib::new()
            .run(&argv(&["prove", "complete", &independent()]))
            .expect_err("independent after the bond");
        assert!(refused.to_string().contains("usage"));
        let reconstructed = run(&document(RECONSTRUCTED_LOG, None));
        let diagnostic = run(&document(RECONSTRUCTED_LOG, Some("diagnostic-line")));
        let fixture = run(&document(FIXTURE_LOG, None));
        assert_eq!(field(&reconstructed, "missing"), "claim 8 support-missing");
        assert_ne!(field(&reconstructed, "occurrence"), DURABLE_SUBJECT);
        assert_eq!(field(&diagnostic, "missing"), "claim 8 support-missing");
        assert_eq!(field(&fixture, "missing"), "claim 8 support-missing");
        if let Some(log) = durable {
            let carried = run(&document(&log, None));
            let missing = field(&carried, "missing");
            assert_eq!(field(&carried, "occurrence"), DURABLE_SUBJECT);
            assert_eq!(field(&carried, "edges"), "1-2 4-5");
            assert!(missing.lines().all(|line| !line.starts_with("claim 8 ")));
            let wrong = run(&document(&log, Some("diagnostic-line")));
            assert_eq!(field(&wrong, "missing"), "claim 8 support-missing");
            let skipped = held.replace("oracle-reviewed", "oracle-skipped");
            let mutated = run(&document(&log, Some(&skipped)));
            assert_eq!(field(&mutated, "occurrence"), DURABLE_SUBJECT);
            assert_eq!(field(&mutated, "missing"), "claim 8 support-missing");
            println!("CANDIDATE_DURABLE_DOMAIN {}", field(&carried, "domain"));
            println!("CANDIDATE_DURABLE_MISSING {}", missing.replace('\n', " "));
        }
        crate::stage_one::set_stage_observation_root(None);
        let _ = std::fs::remove_dir_all(&root);
        println!(
            "CANDIDATE_BIN {}",
            std::env::current_exe().expect("exe").display()
        );
        println!("CANDIDATE_ARGV prove complete <sim-world-completion-evidence-v1>");
        println!("CANDIDATE_OCCURRENCE {DURABLE_SUBJECT}");
    }

    #[test]
    fn an_open_command_log_completed_by_the_owner_is_not_a_seal() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        let log = open_command_log();
        let occurrence = succession_id(&log);
        crate::stage_one::execute_for(&occurrence).expect("stage owner");
        let returned = run(&document(&log, None));
        let missing = field(&returned, "missing");
        assert_eq!(field(&returned, "domain"), "", "{missing}");
        assert_eq!(field(&returned, "occurrence"), occurrence, "{missing}");
        assert!(
            missing
                .lines()
                .all(|line| line != "claim 8 support-missing"),
            "{missing}"
        );
        assert!(
            missing.lines().any(|line| line == "claim 20 support-9"),
            "{missing}"
        );
        assert!(
            missing.lines().any(|line| line == "claim 17 replay-digest"),
            "{missing}"
        );
        assert!(
            missing
                .lines()
                .any(|line| line == "claim 12 artifact-postimage"),
            "{missing}"
        );
        assert!(
            missing
                .lines()
                .any(|line| line == "claim 21 release-missing"),
            "{missing}"
        );
        assert!(
            missing.lines().all(|line| line != "claim 21 support-10"),
            "{missing}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    fn open_command_log() -> String {
        assert!(crate::stage_one::begin_succession());
        let export = "\
export world/succession-export-v1
linux native
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project bramble
input provider/widget observed widget-body
input remote/hostile unavailable -
";
        let change = "drift9a bramble provider/marker observed marker-next";
        for _ in 0..2 {
            let record = crate::succeed::run(export, change).expect("succession");
            crate::stage_one::publish_succession(&record).expect("publish");
        }
        crate::fresh::run(export, change).expect("first fresh");
        crate::fresh::run(export, change).expect("second fresh");
        crate::stage_one::read_succession().expect("retained")
    }

    fn install_command_log() -> String {
        assert!(crate::stage_one::begin_succession());
        let export = "\
export world/succession-export-v1
linux native
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project bramble
input provider/widget observed widget-body
input remote/hostile unavailable -
";
        let change = "drift9a bramble provider/marker observed marker-next";
        let record = crate::succeed::run(export, change).expect("succession");
        crate::stage_one::publish_succession(&record).expect("publish");
        crate::fresh::run(export, change).expect("fresh");
        crate::stage_one::read_succession().expect("retained")
    }

    #[path = "prove_install_fresh.rs"]
    mod prove_install_fresh;
}
