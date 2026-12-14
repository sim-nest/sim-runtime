// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stage-one and cold-stage proof commands.
//!
//! `stage-one` reviews the oracle, freezes the baseline, and runs the
//! mutant refusals for the occurrence the succession owner retained.
//! A caller-chosen occurrence is refused. `cold-stage` runs the loaded
//! cold comparison with reuse disabled and then runs its mutant refusals.

use sim_kernel::{Datum, Symbol};

use crate::WorldError;
use crate::query;

/// Reviews the oracle and freezes stage one, then refuses each mutant.
///
/// # Errors
/// Returns an error when the freeze or any mutant refusal fails.
pub(super) fn stage_one_for(occurrence: &str) -> Result<Datum, WorldError> {
    if occurrence.is_empty() {
        return Err(WorldError::Qualification("occurrence".to_owned()));
    }
    let Some(retained) = crate::stage_one::read_succession() else {
        return Err(WorldError::Qualification("occurrence".to_owned()));
    };
    let owner = crate::succeed::occurrence_of(&retained);
    if occurrence != owner {
        return Err(WorldError::Qualification("usage".to_owned()));
    }
    let stage = crate::stage_one::execute_for(&owner)?;
    crate::stage_one::copied_prediction_is_refused("affected conclusion/01")?;
    crate::stage_one::same_role_is_refused()?;
    crate::stage_one::unreviewed_freeze_is_refused()?;
    crate::stage_one::short_bound_is_refused(10_000, 9_499, 7_000)?;
    crate::stage_one::swapped_set_is_refused()?;
    Ok(stage_one_record(occurrence, &stage))
}

const REFUSED: &str = "refused";

/// Stage-one node this command returns after the one execution and its mutants.
///
/// The five refusal fields are the compiled refusal law. Occurrence, author,
/// reviewer, subject, and the basis counts stay on the node and are not that
/// law. This function does not execute the assay again.
pub(super) fn stage_one_record(occurrence: &str, stage: &crate::stage_one::StageOne) -> Datum {
    node(
        "stage-one-v1",
        vec![
            ("author", text(&stage.author)),
            ("copied", text(REFUSED)),
            ("d1", count(stage.d1)),
            ("d2", count(stage.d2)),
            ("d4", count(stage.d4)),
            ("denominator", count(stage.denominator)),
            ("freeze", text(REFUSED)),
            ("frozen", Datum::Bool(stage.frozen)),
            ("occurrence", text(occurrence)),
            ("reviewer", text(&stage.reviewer)),
            ("roles", text(REFUSED)),
            ("short-bound", text(REFUSED)),
            ("subject", text(&stage.subject)),
            ("swapped", text(REFUSED)),
        ],
    )
}

/// Refusal fields alone, for a succession row that must not carry the occurrence.
///
/// The succession block is the occurrence, so a row placed in that block cannot
/// also quote the occurrence. These five fields are the same literals
/// [`stage_one_record`] writes.
#[cfg(test)]
pub(super) fn refusal_row() -> Datum {
    node(
        "stage-one-v1",
        vec![
            ("copied", text(REFUSED)),
            ("freeze", text(REFUSED)),
            ("roles", text(REFUSED)),
            ("short-bound", text(REFUSED)),
            ("swapped", text(REFUSED)),
        ],
    )
}

/// Runs the loaded cold comparison and its mutant refusals.
///
/// # Errors
/// Returns an error when the comparison or any mutant refusal fails.
pub(super) fn cold_stage_for(occurrence: &str) -> Result<Datum, WorldError> {
    if occurrence.is_empty() {
        return Err(WorldError::Qualification("occurrence".to_owned()));
    }
    let stage = crate::cold_stage::execute_for(occurrence)?;
    crate::cold_stage::scripted_receipt_is_refused("conclusion/01")?;
    crate::cold_stage::contradictory_basis_is_false_reuse()?;
    Ok(cold_stage_record(occurrence, &stage))
}

/// Cold-stage node this command returns after the one execution and its mutants.
///
/// The basis token, the scripted token, and the reuse-disabled flag are the
/// compiled cold law. Occurrence and the basis counts stay on the node and
/// are not that law. This function does not execute the comparison again.
pub(super) fn cold_stage_record(occurrence: &str, stage: &crate::cold_stage::ColdStage) -> Datum {
    node(
        "cold-stage-v1",
        vec![
            ("basis", text(REFUSED)),
            ("d1", count(stage.d1)),
            ("d2", count(stage.d2)),
            ("d4", count(stage.d4)),
            ("denominator", count(stage.denominator)),
            ("false-reuse", count(stage.false_reuse)),
            ("occurrence", text(occurrence)),
            ("reuse-disabled", Datum::Bool(stage.reuse_disabled)),
            ("scripted", text(REFUSED)),
        ],
    )
}

/// Cold refusal fields alone, for a succession row that must not carry the occurrence.
///
/// The succession block is the occurrence. These fields are the same literals
/// [`cold_stage_record`] writes, with reuse disabled.
#[cfg(test)]
pub(super) fn cold_row() -> Datum {
    node(
        "cold-stage-v1",
        vec![
            ("basis", text(REFUSED)),
            ("reuse-disabled", Datum::Bool(true)),
            ("scripted", text(REFUSED)),
        ],
    )
}

/// Refusal fields plus the review digests, without the occurrence.
///
/// The succession block is the occurrence. These digests are the literals
/// the stage command writes for the oracle table and the review document.
#[cfg(test)]
pub(super) fn review_row() -> Datum {
    node(
        "stage-one-v1",
        vec![
            ("author", text(REVIEW_AUTHOR)),
            ("copied", text(REFUSED)),
            ("freeze", text(REFUSED)),
            ("reviewer", text(REVIEW_REVIEWER)),
            ("roles", text(REFUSED)),
            ("short-bound", text(REFUSED)),
            ("swapped", text(REFUSED)),
        ],
    )
}

#[cfg(test)]
const REVIEW_AUTHOR: &str = "77c3cfd480db29a1e3bdca9952f004d9e6c7de805481f164c5ef21d3b56d1ed2";
#[cfg(test)]
const REVIEW_REVIEWER: &str = "2c406c6b0efc6b7ebc39f233b67ffdfa9b7533fe5ade2106f03bf86efeb2f2df";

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

fn count(value: u64) -> Datum {
    query::count_datum(value)
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    use super::super::ProveCommandLib;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    fn node<'a>(value: &'a Datum, tag: &str) -> &'a [(sim_kernel::Symbol, Datum)] {
        let Datum::Node {
            tag: found, fields, ..
        } = value
        else {
            panic!("not a node");
        };
        assert_eq!(found.as_qualified_str(), tag);
        fields
    }

    fn number(value: &Datum, tag: &str, name: &str) -> u64 {
        for (field, inner) in node(value, tag) {
            if field.to_string() == name {
                let Datum::Number(number) = inner else {
                    panic!("{name} is not a number");
                };
                return number.canonical.parse().expect(name);
            }
        }
        panic!("missing {name}");
    }

    fn text_field(value: &Datum, tag: &str, name: &str) -> String {
        for (field, inner) in node(value, tag) {
            if field.to_string() == name {
                let Datum::String(text) = inner else {
                    panic!("{name} is not text");
                };
                return text.clone();
            }
        }
        panic!("missing {name}");
    }

    fn flag(value: &Datum, tag: &str, name: &str) -> bool {
        for (field, inner) in node(value, tag) {
            if field.to_string() == name {
                let Datum::Bool(flag) = inner else {
                    panic!("{name} is not a flag");
                };
                return *flag;
            }
        }
        panic!("missing {name}");
    }

    struct ClearRoot;

    impl Drop for ClearRoot {
        fn drop(&mut self) {
            crate::stage_one::set_stage_observation_root(None);
        }
    }

    #[test]
    fn the_stage_one_command_refuses_a_caller_chosen_occurrence() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        let missing = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "stage-one"]))
            .expect_err("missing occurrence");
        assert!(missing.to_string().contains("occurrence"));
        let chosen = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "stage-one", "pine-glow-9"]))
            .expect_err("caller occurrence");
        assert!(chosen.to_string().contains("occurrence"));
        let view = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "run",
                "stage-one",
                "sim-world-proof-view-v1",
            ]))
            .expect_err("view");
        assert!(view.to_string().contains("usage"));
        crate::stage_one::set_stage_observation_root(None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_cold_stage_command_keeps_reuse_disabled() {
        let missing = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "cold-stage"]))
            .expect_err("missing occurrence");
        assert!(missing.to_string().contains("occurrence"));
        let datum = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "cold-stage", "pine-glow-9"]))
            .expect("cold stage");
        assert_eq!(
            text_field(&datum, "world/cold-stage-v1", "occurrence"),
            "pine-glow-9"
        );
        assert_eq!(number(&datum, "world/cold-stage-v1", "denominator"), 29);
        assert_eq!(number(&datum, "world/cold-stage-v1", "false-reuse"), 0);
        assert_eq!(number(&datum, "world/cold-stage-v1", "d1"), 10_000);
        assert_eq!(number(&datum, "world/cold-stage-v1", "d2"), 9_500);
        assert_eq!(number(&datum, "world/cold-stage-v1", "d4"), 7_000);
        assert!(flag(&datum, "world/cold-stage-v1", "reuse-disabled"));
        assert_eq!(
            text_field(&datum, "world/cold-stage-v1", "scripted"),
            "refused"
        );
        assert_eq!(
            text_field(&datum, "world/cold-stage-v1", "basis"),
            "refused"
        );
        let error = ProveCommandLib::new()
            .run(&argv(&[
                "prove",
                "run",
                "cold-stage",
                "sim-world-proof-view-v1",
            ]))
            .expect_err("view");
        assert!(error.to_string().contains("usage"));
    }

    const RECONSTRUCTED: &str =
        "CHANGE_TEXT pine-glow-9 bramble cedar/lane observed amber\nWORLD_VERSION 1\n";
    const OWNER_TEST: &str = "prove_command::prove_stage::tests::the_guest_records_its_succession_and_a_fresh_process_reads_claim_8";

    fn export_text() -> String {
        "\
export world/succession-export-v1
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project lantern
input provider/widget observed widget-body
input remote/hostile unavailable -
"
        .to_owned()
    }

    fn evidence(log: &str) -> String {
        let mut text = String::from("sim-world-completion-evidence-v1\nsuccession\n");
        text.push_str(log);
        text.push('.');
        text.push('\n');
        text.push_str("edge 4 5\nedge 1 2\n");
        text
    }

    fn complete(document: &str) -> Datum {
        ProveCommandLib::new()
            .run(&argv(&["prove", "complete", document]))
            .expect("complete")
    }

    fn completion_field(value: &Datum, name: &str) -> String {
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

    fn fresh_owner() {
        let root = std::env::var("LC11_OWNER_ROOT").expect("owner root");
        crate::stage_one::set_stage_observation_root(Some(std::path::PathBuf::from(&root)));
        let retained = crate::stage_one::read_succession().expect("retained record");
        let owner = crate::succeed::occurrence_of(&retained);
        let recon = crate::succeed::occurrence_of(RECONSTRUCTED);
        let owner_result = complete(&evidence(&retained));
        let recon_result = complete(&evidence(RECONSTRUCTED));
        let owner_missing = completion_field(&owner_result, "missing");
        let recon_missing = completion_field(&recon_result, "missing");
        let carried = !owner_missing
            .lines()
            .any(|line| line.starts_with("claim 8 "));
        assert!(carried, "{owner_missing}");
        assert!(
            owner_missing
                .lines()
                .any(|line| line == "claim 6 support-6"),
            "{owner_missing}"
        );
        assert_eq!(completion_field(&owner_result, "occurrence"), owner);
        assert_eq!(recon_missing, "claim 8 support-missing");
        assert_ne!(owner, recon);
        println!("FRESH_ARGV prove complete <sim-world-completion-evidence-v1>");
        println!("FRESH_OWNER_OCCURRENCE {owner}");
        println!("FRESH_RECON_OCCURRENCE {recon}");
        println!("FRESH_OWNER_CLAIM_8 {}", u8::from(!carried));
        println!(
            "FRESH_OWNER_DOMAIN {}",
            completion_field(&owner_result, "domain")
        );
        println!("FRESH_OWNER_MISSING {}", owner_missing.replace('\n', " | "));
        println!("FRESH_RECON_MISSING {recon_missing}");
    }

    #[test]
    fn the_guest_records_its_succession_and_a_fresh_process_reads_claim_8() {
        if std::env::var_os("LC11_OWNER_CHILD").is_some() {
            fresh_owner();
            return;
        }
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        let recon = crate::succeed::occurrence_of(RECONSTRUCTED);
        let before_stage = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "stage-one", &recon]))
            .expect_err("stage before the record");
        assert!(before_stage.to_string().contains("occurrence"));
        let before = complete(&evidence(RECONSTRUCTED));
        assert_eq!(
            completion_field(&before, "missing"),
            "claim 8 support-missing"
        );
        println!("BEFORE_STAGE_ARGV sim prove run stage-one {recon}");
        println!("BEFORE_RECON {}", completion_field(&before, "missing"));
        let _ = crate::observe::take_declared_calls();
        let change = "shade-1 lantern provider/shade observed shade-next";
        let export = export_text();
        crate::WorldCommandLib::new()
            .expect("command")
            .run(&argv(&["sim", "succeed", export.as_str(), change]))
            .expect("succeed");
        let retained = crate::stage_one::read_succession().expect("owner record");
        assert!(retained.starts_with(&format!("WORLD_VERSION {}\n", env!("CARGO_PKG_VERSION"))));
        assert!(retained.ends_with('\n'));
        assert!(!retained.contains("SUCCESSION_SSH"));
        assert!(retained.contains("#(world/succession-v1 "));
        let owner = crate::succeed::occurrence_of(&retained);
        assert_ne!(owner, recon);
        let after_stage = ProveCommandLib::new()
            .run(&argv(&["prove", "run", "stage-one", &recon]))
            .expect_err("reconstruction after the record");
        assert!(after_stage.to_string().contains("usage"));
        let after = complete(&evidence(RECONSTRUCTED));
        assert_eq!(
            completion_field(&after, "missing"),
            "claim 8 support-missing"
        );
        println!("OWNER_ARGV sim succeed <export world/succession-export-v1> <{change}>");
        println!("OWNER_OCCURRENCE {owner}");
        println!("RECON_OCCURRENCE {recon}");
        println!("AFTER_STAGE usage");
        println!("AFTER_RECON {}", completion_field(&after, "missing"));
        let exe = std::env::current_exe().expect("exe");
        let child = std::process::Command::new(&exe)
            .env("LC11_OWNER_CHILD", "1")
            .env("LC11_OWNER_ROOT", &root)
            .arg("--exact")
            .arg(OWNER_TEST)
            .arg("--nocapture")
            .arg("--test-threads=1")
            .output()
            .expect("fresh process");
        let child_out = String::from_utf8_lossy(&child.stdout);
        let child_err = String::from_utf8_lossy(&child.stderr);
        assert!(
            child.status.success(),
            "fresh process status {}\n{child_out}\n{child_err}",
            child.status
        );
        assert!(child_out.contains(&format!("FRESH_OWNER_OCCURRENCE {owner}")));
        assert!(child_out.contains("FRESH_OWNER_CLAIM_8 0"));
        assert!(child_out.contains("FRESH_RECON_MISSING claim 8 support-missing"));
        println!("{child_out}");
        crate::stage_one::set_stage_observation_root(None);
        let _ = std::fs::remove_dir_all(root);
    }

    const SUPPORT_TEST: &str = "prove_command::prove_stage::tests::the_stage_commands_record_support_6_for_a_fresh_process";

    fn fresh_support() {
        let root = std::env::var("LC11_SUPPORT_ROOT").expect("support root");
        crate::stage_one::set_stage_observation_root(Some(std::path::PathBuf::from(&root)));
        let retained = crate::stage_one::read_succession().expect("retained record");
        let owner = crate::succeed::occurrence_of(&retained);
        let result = complete(&evidence(&retained));
        let missing = completion_field(&result, "missing");
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(
            !missing.lines().any(|line| line == "claim 6 support-6"),
            "{missing}"
        );
        println!("FRESH_SUPPORT_OCCURRENCE {owner}");
        println!("FRESH_SUPPORT_CLAIM_6 0");
        println!("FRESH_SUPPORT_CLAIM_8 0");
    }

    #[test]
    fn the_stage_commands_record_support_6_for_a_fresh_process() {
        if std::env::var_os("LC11_SUPPORT_CHILD").is_some() {
            fresh_support();
            return;
        }
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        let change = "shade-1 lantern provider/shade observed shade-next";
        let export = export_text();
        crate::WorldCommandLib::new()
            .expect("command")
            .run(&argv(&["sim", "succeed", export.as_str(), change]))
            .expect("succeed");
        let retained = crate::stage_one::read_succession().expect("owner record");
        let owner = crate::succeed::occurrence_of(&retained);
        ProveCommandLib::new()
            .run(&argv(&["prove", "run", "stage-one", &owner]))
            .expect("stage-one");
        ProveCommandLib::new()
            .run(&argv(&["prove", "run", "cold-stage", &owner]))
            .expect("cold-stage");
        let exe = std::env::current_exe().expect("exe");
        let child = std::process::Command::new(&exe)
            .env("LC11_SUPPORT_CHILD", "1")
            .env("LC11_SUPPORT_ROOT", &root)
            .arg("--exact")
            .arg(SUPPORT_TEST)
            .arg("--nocapture")
            .arg("--test-threads=1")
            .output()
            .expect("fresh process");
        let child_out = String::from_utf8_lossy(&child.stdout);
        let child_err = String::from_utf8_lossy(&child.stderr);
        assert!(
            child.status.success(),
            "fresh process status {}\n{child_out}\n{child_err}",
            child.status
        );
        assert!(child_out.contains(&format!("FRESH_SUPPORT_OCCURRENCE {owner}")));
        assert!(child_out.contains("FRESH_SUPPORT_CLAIM_6 0"));
        assert!(child_out.contains("FRESH_SUPPORT_CLAIM_8 0"));
        println!("{child_out}");
        crate::stage_one::set_stage_observation_root(None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_open_log_keeps_the_guest_commands_and_clears_support_10() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        let world = crate::WorldCommandLib::new().expect("command");
        world.run(&argv(&["sim", "retain"])).expect("retain");
        let export = "\
export world/succession-export-v1
package sim-run 0.3.10 registry
package sim-lib-world 0.1.36 registry
linux native
project bramble
input census/count observed tally
";
        let change = "aspen-glow-10 bramble cedar/lane observed amber";
        for _ in 0..2 {
            world
                .run(&argv(&["sim", "succeed", export, change]))
                .expect("succeed");
        }
        for _ in 0..2 {
            world
                .run(&argv(&["sim", "fresh", export, change]))
                .expect("fresh");
        }
        let retained = crate::stage_one::read_succession().expect("log");
        assert_eq!(
            retained.matches("#(world/succession-v1 ").count(),
            2,
            "{retained}"
        );
        assert_eq!(
            retained.matches("#(world/fresh-v1 ").count(),
            2,
            "{retained}"
        );
        assert!(retained.contains("(closed \"linux\")"), "{retained}");
        assert!(!retained.contains("shade-1"), "{retained}");
        let owner = crate::succeed::occurrence_of(&retained);
        ProveCommandLib::new()
            .run(&argv(&["prove", "run", "stage-one", &owner]))
            .expect("stage-one");
        let missing = completion_field(&complete(&evidence(&retained)), "missing");
        assert!(
            !missing.lines().any(|line| line.starts_with("claim 8 ")),
            "{missing}"
        );
        assert!(
            !missing.lines().any(|line| line == "claim 18 support-5"),
            "{missing}"
        );
        assert!(
            !missing.lines().any(|line| line == "claim 21 support-10"),
            "{missing}"
        );
        let recon = complete(&evidence(RECONSTRUCTED));
        assert_eq!(
            completion_field(&recon, "missing"),
            "claim 8 support-missing"
        );
        crate::stage_one::set_stage_observation_root(None);
        let _ = std::fs::remove_dir_all(root);
    }
}
