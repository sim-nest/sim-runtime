// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use sim_kernel::Datum;

use super::super::{LinuxBoundary, SealDomain, native_bundle_from_log};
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
    let _clear = ClearObservationRoot;
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    let proof = super::linux_stage_lines::issue_observed_proof("world-final");
    let other = super::linux_stage_lines::issue_observed_proof("other-occurrence");
    crate::stage_one::set_stage_observation_root(None);
    let proof_token = proof.digest_token();
    let other_token = other.digest_token();
    assert_eq!(
        super::super::NativeStageProof::parse_token(&proof_token).as_ref(),
        Some(&proof)
    );
    assert_ne!(
        proof.stage_one.stage.occurrence,
        other.stage_one.stage.occurrence
    );
    let (silence, fast) = silence_line(&root, CHANGE_A, &file_a, &proof_token);
    assert!(
        silence.starts_with("REFUSE ")
            && silence.contains("support-9")
            && silence.contains("PARSED"),
        "five-second silence did not leave support 9\n{silence}"
    );
    let fast_max: u128 = fast
        .strip_prefix("max=")
        .unwrap_or(&fast)
        .parse()
        .expect("fast max");
    assert!(
        fast_max < 5_000_000_000,
        "later acquisition of the same lock was not fast\n{fast}"
    );

    let mut first_round = Vec::new();
    let mut second_round = Vec::new();
    for _ in 0..2 {
        let round = if first_round.is_empty() {
            &mut first_round
        } else {
            &mut second_round
        };
        round.push(expect_own(derive_line(
            &root,
            CHANGE_A,
            &file_a,
            &proof_token,
        )));
        round.push(expect_own(derive_line(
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
        round.push(expect_other(derive_line(
            &root,
            CHANGE_A,
            &file_a,
            &other_token,
        )));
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
    let root = std::env::var("SIM_WORLD_TRIAL_SPECIMEN").expect("specimen");
    let lib = crate::command::WorldCommandLib::new().expect("world command");
    let argv = [
        "sim",
        "deliver",
        "native",
        root.as_str(),
        "ci/sim-kernel",
        "green",
        "provider/marker",
        "marker-next",
        change.as_str(),
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    let record = crate::command::dispatch_argv(&lib, &argv).expect("deliver");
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
    inputs.0.human_selection = replay_selection(&selection);
    (inputs.1.replay_digest, inputs.2.replay_digest) =
        super::super::replay_inputs(&inputs.2.fresh).expect("selected comparison");
    inputs.2.linux = LinuxBoundary::Native;
    let token = std::env::var("SIM_WORLD_STAGE_PROOF").expect("stage proof");
    let parsed = super::super::NativeStageProof::parse_token(&token);
    let mark = if parsed.is_some() {
        "PARSED"
    } else {
        "MISSING"
    };
    let pause = if std::env::var_os("SIM_WORLD_CLEANUP_SILENCE").is_some() {
        Duration::from_secs(5)
    } else {
        Duration::ZERO
    };
    inputs.1.artifacts[0].postimage = POSTIMAGE.to_owned();
    inputs.4[0].scope = "linux".to_owned();
    match crate::ProveCommandLib::complete_native(
        &inputs.0,
        &inputs.1,
        &inputs.2,
        &inputs.3,
        &inputs.4,
        parsed.as_ref(),
        pause,
    ) {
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
                "TRIAL_DERIVE CREDIT domain={:?} supports={supports} digest={} {mark}",
                seal.domain, seal.digest.value
            );
        }
        Err(gaps) => {
            let reasons = gaps
                .iter()
                .map(|gap| gap.reason.as_str())
                .collect::<Vec<_>>()
                .join("|");
            println!("TRIAL_DERIVE REFUSE {reasons} {mark}");
        }
    }
    if pause.is_zero() {
        return;
    }
    let intervals =
        crate::converge::native_store::measure_lock_hold(&journal_dir(), Duration::ZERO)
            .expect("later acquisition");
    let max = intervals.iter().copied().max().unwrap_or(u128::MAX);
    println!("TRIAL_FAST max={max}");
}

fn child_recover() {
    let change = std::env::var("SIM_WORLD_NATIVE_CHANGE").expect("change");
    let record = crate::recover::command(&["native".to_owned(), change]).expect("recover");
    println!("TRIAL_RECOVER {}", crate::command::render(&record));
}

fn replay_selection(selection: &str) -> String {
    format!("drift9a bramble provider/marker observed {selection}")
}

fn qualified_log(selection: &str, replay: &str) -> String {
    let sentence = replay_selection(selection);
    format!(
        "\
WORLD_VERSION 0.1.32
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{POSTIMAGE}\") (reason \"landed\") (writes 1) (change \"{selection}\"))
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{POSTIMAGE}\") (reason \"already-landed\") (writes 0) (change \"{selection}\"))
#(world/succession-v1 (change \"drift9a\") (change-id \"{selection}\") (closed \"linux\") (converge-second 0) (deliver-second 0) (effects 0) (holds 0) (linux \"native\") (origin \"registry\") (recovery \"match\") (resident true) (subprocesses 0) (selection \"{sentence}\"))
#(world/succession-v1 (change \"drift9a\") (change-id \"{selection}\") (closed \"linux\") (converge-second 0) (deliver-second 0) (effects 0) (holds 0) (linux \"native\") (origin \"registry\") (recovery \"match\") (resident true) (subprocesses 0) (selection \"{sentence}\"))
#(world/fresh-v1 (change \"drift9a\") (effects 0) (linux \"native\") (project \"bramble\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"native\") (recovered \"drift9a\") (compared \"{sentence}\"))
#(world/fresh-v1 (change \"drift9a\") (effects 0) (linux \"native\") (project \"bramble\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"native\") (recovered \"drift9a\") (compared \"{sentence}\"))
#(world/converge-v1 (case \"preserve\") (effects 0) (invokes 5) (resident true) (subprocesses 0) (change \"{selection}\"))
#(world/converge-v1 (case \"native\") (effects 0) (invokes 0) (resident true) (subprocesses 0) (change \"{selection}\"))
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
{replay}
#(world/recover-v1 (case \"stop\") (effects 0) (invokes 8) (resident true) (subprocesses 0))
#(world/recover-v1 (case \"native\") (effects 0) (invokes 0) (resident true) (subprocesses 0))
"
    )
}

fn commit(dir: &Path, change: &str) {
    let specimen = dir.join("specimen");
    fs::create_dir_all(&specimen).expect("specimen");
    fs::write(specimen.join("marker-next"), b"marker-next").expect("marker");
    let line = marker(
        &spawn(
            dir,
            "commit",
            &[
                ("SIM_WORLD_NATIVE_CHANGE", change),
                (
                    "SIM_WORLD_TRIAL_SPECIMEN",
                    specimen.to_str().expect("specimen path"),
                ),
            ],
        ),
        "TRIAL_COMMIT ",
    );
    assert!(
        line.contains("#(world/deliver-v1 ")
            && line.contains("(noop false)")
            && line.contains("world/deliver-observation-v1"),
        "named delivery did not retain its observation\n{line}"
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

fn silence_line(dir: &Path, selection: &str, body: &Path, proof: &str) -> (String, String) {
    let stdout = spawn(
        dir,
        "derive",
        &[
            ("SIM_WORLD_TRIAL_SELECTION", selection),
            (
                "SIM_WORLD_TRIAL_BODY_FILE",
                body.to_str().expect("body path"),
            ),
            ("SIM_WORLD_STAGE_PROOF", proof),
            ("SIM_WORLD_CLEANUP_SILENCE", "1"),
        ],
    );
    (
        marker(&stdout, "TRIAL_DERIVE "),
        marker(&stdout, "TRIAL_FAST "),
    )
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

fn expect_own(line: String) -> String {
    assert!(
        line.starts_with("CREDIT ") && line.contains("PARSED"),
        "own delivery was not credited from parsed stage evidence\n{line}"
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
        line.starts_with("REFUSE ") && line.contains(&reason) && line.contains("PARSED"),
        "substituted delivery was not refused for {selection}\n{line}"
    );
    assert!(
        !line.starts_with("CREDIT"),
        "substituted delivery was credited\n{line}"
    );
    line
}

fn expect_other(line: String) -> String {
    assert!(
        line.starts_with("REFUSE ") && line.contains("support-6") && line.contains("PARSED"),
        "another occurrence cleared support 6 or did not parse\n{line}"
    );
    assert!(
        !line.contains("delivery-replay:"),
        "another occurrence was charged a replay gap\n{line}"
    );
    assert!(
        !line.starts_with("CREDIT "),
        "another occurrence was credited\n{line}"
    );
    line
}

struct ClearObservationRoot;

impl Drop for ClearObservationRoot {
    fn drop(&mut self) {
        crate::stage_one::set_stage_observation_root(None);
    }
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
