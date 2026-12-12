// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use sim_kernel::Datum;

use super::super::{LinuxBoundary, SealDomain, derive_completion, native_bundle_from_log};
use super::proved;

const TEST: &str = "completion::tests::named_delivery_trial::a_named_delivery_replay_credits_its_own_change_and_refuses_the_other";
const CHANGE_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CHANGE_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const CHANGE_C: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
const POSTIMAGE: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
const HEAD: &str = "e178aeacff702e626af81f3e92f9bd7facd17b2a";

#[test]
fn a_named_delivery_replay_credits_its_own_change_and_refuses_the_other() {
    if let Ok(role) = std::env::var("SIM_WORLD_NATIVE_CHILD") {
        match role.as_str() {
            "commit" => child_commit(),
            "replay" => child_replay(),
            "derive" => child_derive(),
            "recover" => child_recover(),
            other => panic!("unexpected child {other}"),
        }
        return;
    }

    let root = journal_root();
    let before = recover_line(&root, CHANGE_A);
    assert!(
        before.contains("world/recover-gap-v1"),
        "uncommitted recovery credited a delivery\n{before}"
    );
    assert!(
        before.contains("native-uncommitted"),
        "uncommitted recovery used the wrong gap\n{before}"
    );

    commit(&root, CHANGE_A);
    let first = recover_line(&root, CHANGE_A);
    let cold = recover_line(&root, CHANGE_A);
    assert_eq!(first, cold, "cold recovery repeated a different effect");
    assert_recover_quiet(&first, CHANGE_A);

    commit(&root, CHANGE_B);
    let first_b = recover_line(&root, CHANGE_B);
    let cold_b = recover_line(&root, CHANGE_B);
    assert_eq!(first_b, cold_b, "cold recovery of B changed");
    assert_recover_quiet(&first_b, CHANGE_B);
    let missing = recover_line(&root, CHANGE_C);
    assert!(
        missing.contains("native-uncommitted"),
        "recovery of an uncommitted change followed a different original\n{missing}"
    );

    let body_a = replay(&root, CHANGE_A);
    let body_b = replay(&root, CHANGE_B);
    assert_ne!(
        body_a, body_b,
        "the two delivery exports are the same record"
    );
    assert!(body_a.contains(CHANGE_A) && !body_a.contains(CHANGE_B));
    assert!(body_b.contains(CHANGE_B) && !body_b.contains(CHANGE_A));
    let file_a = root.join(format!("replay-{CHANGE_A}.body"));
    let file_b = root.join(format!("replay-{CHANGE_B}.body"));
    let proof = super::linux_stage_lines::observed_proof();
    let proof_token = proof.digest_token();
    assert_eq!(
        super::super::NativeStageProof::parse_token(&proof_token).as_ref(),
        Some(&proof)
    );

    let mut first_round = Vec::new();
    let mut second_round = Vec::new();
    for _ in 0..2 {
        let round = if first_round.is_empty() {
            &mut first_round
        } else {
            &mut second_round
        };
        round.push(expect_credit(derive_line(
            &root,
            CHANGE_A,
            &file_a,
            &proof_token,
        )));
        round.push(expect_credit(derive_line(
            &root,
            CHANGE_B,
            &file_b,
            &proof_token,
        )));
        round.push(expect_refuse(
            derive_line(&root, CHANGE_A, &file_b, &proof_token),
            CHANGE_A,
        ));
        round.push(expect_refuse(
            derive_line(&root, CHANGE_B, &file_a, &proof_token),
            CHANGE_B,
        ));
    }
    assert_eq!(first_round, second_round, "the repeated trial changed");
    for (index, line) in first_round.iter().enumerate() {
        println!("TRIAL_ROUND 1 {index} {line}");
    }
    for (index, line) in second_round.iter().enumerate() {
        println!("TRIAL_ROUND 2 {index} {line}");
    }
    println!("TRIAL_RECOVER before {before}");
    println!("TRIAL_RECOVER A {first}");
    println!("TRIAL_RECOVER A-cold {cold}");
    println!("TRIAL_RECOVER B {first_b}");
    println!("TRIAL_RECOVER B-cold {cold_b}");
    println!("TRIAL_RECOVER C {missing}");
    let _ = fs::remove_dir_all(&root);
}

fn child_commit() {
    let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").expect("change");
    let record = crate::deliver::command(&["native".to_owned(), change]).expect("deliver");
    println!("TRIAL_COMMIT {}", crate::command::render(&record));
}

fn child_replay() {
    let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").expect("change");
    let record =
        crate::deliver::command(&["native-fixed".to_owned(), change.clone()]).expect("replay");
    let view = string_field(&record, "view").expect("delivery view");
    let opened = crate::deliver::open_delivery_view(&view)
        .expect("view open")
        .expect("view decoded");
    let body = export_body(&view);
    assert_eq!(
        crate::command::render(&opened),
        body,
        "the decoder dropped the delivery export"
    );
    assert_eq!(
        string_field(&opened, "change").as_deref(),
        Some(change.as_str())
    );
    assert_eq!(
        string_field(&opened, "publication").as_deref(),
        Some(format!("deliver/native/{change}")).as_deref()
    );
    let path = journal_dir().join(format!("replay-{change}.body"));
    fs::write(&path, &body).expect("replay body");
    println!("TRIAL_REPLAY change={change} bytes={}", body.len());
}

fn child_derive() {
    let selection = std::env::var("SIM_WORLD_TRIAL_SELECTION").expect("selection");
    let path = std::env::var("SIM_WORLD_TRIAL_BODY_FILE").expect("body file");
    let replay = fs::read_to_string(&path).expect("replay body");
    let replay = replay.trim();
    let log = qualified_log(&selection, replay);
    let mut inputs = proved();
    inputs.2.fresh = native_bundle_from_log(&log).expect("native bundle");
    inputs.2.linux = LinuxBoundary::Native;
    let token = std::env::var("SIM_WORLD_STAGE_PROOF").expect("stage proof");
    inputs.2.stages =
        Some(super::super::NativeStageProof::parse_token(&token).expect("stage proof"));
    inputs.1.artifacts[0].postimage = POSTIMAGE.to_owned();
    inputs.4[0].scope = "linux".to_owned();
    match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => {
            assert_eq!(seal.domain, SealDomain::LinuxNative);
            let supports = seal
                .linux_supports()
                .map(|items| {
                    items
                        .iter()
                        .map(|item| item.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_else(|| "none".to_owned());
            println!(
                "TRIAL_DERIVE CREDIT domain={:?} supports={supports} digest={}",
                seal.domain, seal.digest.value
            );
        }
        Err(gaps) => {
            let reasons = gaps
                .iter()
                .map(|gap| gap.reason.as_str())
                .collect::<Vec<_>>()
                .join("|");
            println!("TRIAL_DERIVE REFUSE {reasons}");
        }
    }
}

fn child_recover() {
    let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").expect("change");
    let record = crate::recover::command(&["native".to_owned(), change]).expect("recover");
    println!("TRIAL_RECOVER {}", crate::command::render(&record));
}

fn qualified_log(selection: &str, replay: &str) -> String {
    format!(
        "\
WORLD_VERSION 0.1.32
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{POSTIMAGE}\") (reason \"landed\") (writes 1))
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{POSTIMAGE}\") (reason \"already-landed\") (writes 0))
#(world/succession-v1 (change \"drift9a\") (change-id \"{selection}\") (closed \"linux\") (converge-second 0) (deliver-second 0) (effects 0) (holds 0) (linux \"native\") (origin \"registry\") (recovery \"match\") (resident true) (subprocesses 0))
#(world/succession-v1 (change \"drift9a\") (change-id \"{selection}\") (closed \"linux\") (converge-second 0) (deliver-second 0) (effects 0) (holds 0) (linux \"native\") (origin \"registry\") (recovery \"match\") (resident true) (subprocesses 0))
#(world/fresh-v1 (change \"drift9a\") (effects 0) (linux \"native\") (project \"bramble\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"native\"))
#(world/fresh-v1 (change \"drift9a\") (effects 0) (linux \"native\") (project \"bramble\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"native\"))
#(world/converge-v1 (case \"preserve\") (effects 0) (invokes 5) (resident true) (subprocesses 0))
#(world/converge-v1 (case \"native\") (effects 0) (invokes 0) (resident true) (subprocesses 0))
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
{replay}
#(world/recover-v1 (case \"stop\") (effects 0) (invokes 8) (resident true) (subprocesses 0))
#(world/recover-v1 (case \"native\") (effects 0) (invokes 0) (resident true) (subprocesses 0))
"
    )
}

fn commit(dir: &Path, change: &str) {
    let line = marker(
        &spawn(dir, "commit", &[("SIM_WORLD_NATIVE_CHANGE", change)]),
        "TRIAL_COMMIT ",
    );
    assert!(
        line.contains("#(world/deliver-v1 ") && line.contains("(noop false)"),
        "named delivery did not commit\n{line}"
    );
}

fn replay(dir: &Path, change: &str) -> String {
    let line = marker(
        &spawn(dir, "replay", &[("SIM_WORLD_NATIVE_CHANGE", change)]),
        "TRIAL_REPLAY ",
    );
    assert!(line.contains(&format!("change={change}")), "{line}");
    let body = fs::read_to_string(dir.join(format!("replay-{change}.body"))).expect("replay body");
    let body = body.trim().to_owned();
    assert!(body.contains(&format!("deliver/native/{change}")), "{body}");
    body
}

fn derive_line(dir: &Path, selection: &str, body: &Path, proof: &str) -> String {
    marker(
        &spawn(
            dir,
            "derive",
            &[
                ("SIM_WORLD_TRIAL_SELECTION", selection),
                (
                    "SIM_WORLD_TRIAL_BODY_FILE",
                    body.to_str().expect("body path"),
                ),
                ("SIM_WORLD_STAGE_PROOF", proof),
            ],
        ),
        "TRIAL_DERIVE ",
    )
}

fn expect_credit(line: String) -> String {
    assert!(
        line.starts_with("CREDIT ") && line.contains("domain=LinuxNative"),
        "own delivery was refused\n{line}"
    );
    assert!(
        line.contains("supports=1,2,3,4,5,6,7,8,9,10"),
        "linux supports are incomplete\n{line}"
    );
    assert!(
        !line.contains("delivery-replay:"),
        "own delivery was charged a replay gap\n{line}"
    );
    line
}

fn expect_refuse(line: String, selection: &str) -> String {
    let reason = format!("delivery-replay:{selection}");
    assert!(
        line.starts_with("REFUSE ") && line.contains(&reason),
        "substituted delivery was not refused for {selection}\n{line}"
    );
    assert!(
        !line.starts_with("CREDIT"),
        "substituted delivery was credited\n{line}"
    );
    line
}

fn recover_line(dir: &Path, change: &str) -> String {
    marker(
        &spawn(dir, "recover", &[("SIM_WORLD_NATIVE_CHANGE", change)]),
        "TRIAL_RECOVER ",
    )
}

fn assert_recover_quiet(line: &str, change: &str) {
    assert!(
        line.contains("#(world/recover-v1 ")
            && line.contains("(case \"native\")")
            && line.contains("(effects 0)")
            && line.contains("(invokes 0)"),
        "recovery of {change} repeated work\n{line}"
    );
    assert!(
        !line.contains("recover-gap"),
        "committed recovery was a gap\n{line}"
    );
}

fn journal_root() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/named-delivery-trial");
    fs::create_dir_all(&base).expect("trial base");
    let dir = fs::canonicalize(&base)
        .expect("canonical trial base")
        .join(format!("trial-{nanos}"));
    fs::create_dir(&dir).expect("journal root");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    dir
}

fn journal_dir() -> PathBuf {
    PathBuf::from(std::env::var("SIM_WORLD_NATIVE_DIR").expect("journal dir"))
}

fn export_body(view: &str) -> String {
    let rest = view
        .strip_prefix("sim-world-delivery-view-v1 ")
        .expect("view header");
    let (_digest, body) = rest.split_once(' ').expect("view digest");
    body.to_owned()
}

fn string_field(record: &Datum, name: &str) -> Option<String> {
    let Datum::Node { fields, .. } = record else {
        return None;
    };
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(value);
    }
    match found {
        Some(Datum::String(value)) => Some(value.clone()),
        _ => None,
    }
}

fn spawn(dir: &Path, role: &str, extra: &[(&str, &str)]) -> String {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_NATIVE_CHILD", role)
        .env("SIM_WORLD_NATIVE_DIR", dir)
        .stdin(Stdio::null());
    for (key, value) in extra {
        command.env(key, value);
    }
    let output = command.output().expect("fresh process");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "fresh {role} process failed\n{stdout}\n{stderr}"
    );
    stdout
}

fn marker(stdout: &str, prefix: &str) -> String {
    let (_, rest) = stdout
        .split_once(prefix)
        .unwrap_or_else(|| panic!("missing {prefix}\n{stdout}"));
    rest.lines().next().unwrap_or(rest).trim().to_owned()
}
