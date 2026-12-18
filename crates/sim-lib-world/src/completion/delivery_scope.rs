// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A cached native replay is not fulfillment of the selected delivery.
//!
//! Prediction: the succession names `provider/marker` and `marker-next`.
//! The loaded writer nests one local observation for that provider beside
//! one uncertain native-capability refusal for `ci/sim-kernel` with zero
//! dispatches. That record credits. The same writer refuses when the file
//! bytes differ, when the observation is omitted, and when the uncertain
//! action names `provider/marker`. The recovery row stays. The two replay
//! lines are the same bytes. The qualified log, which has no action list,
//! is not this case.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sim_kernel::{Datum, Symbol};

use crate::command::{WorldCommandLib, dispatch_argv};

const SELECTOR: &str = "provider/marker";
const OBSERVED: &str = "marker-next";
const OTHER: &str = "ci/sim-kernel";
const WRONG: &str = "not-the-body";
const TEST: &str = "completion::tests::linux_stage_lines::delivery_scope::a_cached_native_replay_does_not_fulfill_a_required_delivery";
const RECOVER: &str = "#(world/recover-v1 (case \"native\") (effects 0) (invokes 0) (resident true) (subprocesses 0))";

#[test]
fn a_cached_native_replay_does_not_fulfill_a_required_delivery() {
    if std::env::var_os("SIM_WORLD_DELIVERY_CHILD").is_some() {
        child_action();
        return;
    }
    let base = super::super::linux_native_tests::succession_log(true);
    let selection = field_text(&first_line(&base, "#(world/succession-v1 "), "selection");
    assert_eq!(
        selection,
        format!("drift9a bramble {SELECTOR} observed {OBSERVED}")
    );
    let replay = nth_line(&base, "#(world/deliver-v1 ", 1);
    assert!(base.contains(RECOVER), "{base}");

    let root = target_dir();
    let matched = Remove(destination(&root, "matched", Some(OBSERVED.as_bytes())));
    let different = Remove(destination(&root, "different", Some(WRONG.as_bytes())));
    let absent = Remove(destination(&root, "absent", None));
    refused_destination(&matched.0);

    let credit = written(&matched.0, OTHER, "green");
    let unmatched = written(&different.0, OTHER, "green");
    let required = written(&matched.0, SELECTOR, OBSERVED);
    let omitted = omitted_record(OTHER, "green");
    assert_writer(&credit, true, OTHER, &matched.0);
    assert_writer(&unmatched, false, OTHER, &different.0);
    assert_writer(&required, true, SELECTOR, &matched.0);
    assert_omitted(&omitted, OTHER);
    assert!(
        !crate::command::render(&unmatched).contains(WRONG),
        "the writer copied the file"
    );
    let absent_record = written(&absent.0, OTHER, "green");
    assert_writer(&absent_record, false, OTHER, &absent.0);

    let credit_log = replace_first(&base, &render_line(&credit));
    let unmatched_log = replace_first(&base, &render_line(&unmatched));
    let required_log = replace_first(&base, &render_line(&required));
    let omitted_log = replace_first(&base, &render_line(&omitted));
    for log in [&credit_log, &unmatched_log, &required_log, &omitted_log] {
        assert_eq!(nth_line(log, "#(world/deliver-v1 ", 1), replay);
        assert!(log.contains(RECOVER), "{log}");
    }
    assert_ne!(nth_line(&credit_log, "#(world/deliver-v1 ", 0), replay);

    assert_credit(&judge(&credit_log));
    assert_open(&judge(&unmatched_log));
    assert_open(&judge(&required_log));
    assert_open(&judge(&omitted_log));
}

fn refused_destination(root: &Path) {
    let path = root.display().to_string();
    for (selector, observed) in [(OTHER, OBSERVED), (SELECTOR, ".."), (SELECTOR, "a/b")] {
        let error = dispatch_err(&["sim", "deliver", "destination", &path, selector, observed]);
        assert!(error.contains("not a local observation"), "{error}");
    }
}

fn assert_observation(record: &Datum, matched: bool, root: &Path) {
    let rendered = crate::command::render(record);
    let fields = node_fields(record, "world/deliver-observation-v1", &rendered);
    assert_eq!(
        bool_text(fields, "matched"),
        matched.to_string(),
        "{rendered}"
    );
    assert_eq!(text(fields, "observed"), OBSERVED, "{rendered}");
    assert_eq!(text(fields, "selector"), SELECTOR, "{rendered}");
    assert_eq!(text(fields, "dispatches"), "0", "{rendered}");
    assert_eq!(text(fields, "effects"), "0", "{rendered}");
    assert!(
        !rendered.contains(&root.display().to_string()),
        "{rendered}"
    );
    assert!(!rendered.contains("/home/"), "{rendered}");
}

fn assert_refusal_action(record: &Datum, selector: &str) {
    let rendered = crate::command::render(record);
    let fields = node_fields(record, "world/deliver-v1", &rendered);
    assert_eq!(text(fields, "realization"), "native", "{rendered}");
    assert_eq!(bool_text(fields, "noop"), "false", "{rendered}");
    assert_eq!(text(fields, "dispatches"), "0", "{rendered}");
    assert_eq!(text(fields, "effects"), "0", "{rendered}");
    assert_eq!(text(fields, "performer-calls"), "0", "{rendered}");
    let Datum::Vector(actions) = find(fields, "actions") else {
        panic!("actions missing\n{rendered}");
    };
    assert_eq!(actions.len(), 1, "{rendered}");
    let action = node_fields(&actions[0], "world/deliver-action-v1", &rendered);
    assert_eq!(text(action, "selector"), selector, "{rendered}");
    assert_eq!(text(action, "class"), "uncertain", "{rendered}");
    assert_eq!(
        text(action, "provenance"),
        "native-capability-missing",
        "{rendered}"
    );
    assert_eq!(text(action, "dispatches"), "0", "{rendered}");
    assert_eq!(text(action, "acknowledgement"), "unsent", "{rendered}");
}

fn assert_credit(line: &str) {
    assert!(line.starts_with("CREDIT "), "{line}");
    assert!(!line.contains("delivery-unfulfilled"), "{line}");
    assert!(!line.contains(OTHER), "{line}");
    assert!(!line.contains("delivery-replay:"), "{line}");
}

fn assert_open(line: &str) {
    let rest = line
        .strip_prefix("REFUSE ")
        .unwrap_or_else(|| panic!("expected a refusal\n{line}"));
    let reasons: Vec<&str> = rest.split('|').collect();
    assert!(
        reasons.contains(&"delivery-unfulfilled:provider/marker"),
        "{line}"
    );
}

fn judge(log: &str) -> String {
    let inputs = super::inputs_for(log);
    let first = derive(&inputs);
    let second = derive(&inputs);
    assert_eq!(first, second, "the repeated derivation changed");
    first
}

fn derive(
    inputs: &(
        crate::completion::SelectedRoadmap,
        crate::completion::RebuiltExecution,
        crate::completion::EvidenceCatalog,
        crate::completion::CheckerCatalog,
        Vec<crate::completion::AuthorityTransfer>,
    ),
) -> String {
    match crate::completion::derive_completion(
        &inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4,
    ) {
        Ok(seal) => {
            assert_eq!(seal.domain, crate::completion::SealDomain::LinuxNative);
            assert_eq!(seal.linux_supports(), Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
            assert_eq!(seal.claims.len(), 25);
            format!("CREDIT {}", seal.digest.value)
        }
        Err(gaps) => {
            let mut reasons = gaps
                .iter()
                .map(|gap| gap.reason.clone())
                .collect::<Vec<_>>();
            reasons.sort();
            reasons.dedup();
            format!("REFUSE {}", reasons.join("|"))
        }
    }
}

fn assert_writer(record: &Datum, matched: bool, action: &str, root: &Path) {
    let rendered = crate::command::render(record);
    let fields = node_fields(record, "world/deliver-v1", &rendered);
    assert_refusal_action(record, action);
    assert_observation(find(fields, "destination"), matched, root);
    assert!(rendered.starts_with("#(world/deliver-v1 "), "{rendered}");
    assert!(
        rendered.contains("world/deliver-observation-v1"),
        "{rendered}"
    );
}

fn assert_omitted(record: &Datum, action: &str) {
    let rendered = crate::command::render(record);
    let fields = node_fields(record, "world/deliver-v1", &rendered);
    assert!(
        fields
            .iter()
            .all(|(symbol, _)| symbol.as_qualified_str() != "destination"),
        "{rendered}"
    );
    assert!(!rendered.contains("deliver-observation-v1"), "{rendered}");
    assert_refusal_action(record, action);
}

fn render_line(record: &Datum) -> String {
    let line = crate::command::render(record);
    assert!(crate::deliver::parse_datum(&line).is_some(), "{line}");
    assert!(!line.contains('\n'), "{line}");
    line
}

fn replace_first(log: &str, line: &str) -> String {
    let mut replaced = false;
    let mut out = String::new();
    for existing in log.lines() {
        if !replaced && existing.starts_with("#(world/deliver-v1 ") {
            out.push_str(line);
            replaced = true;
        } else {
            out.push_str(existing);
        }
        out.push('\n');
    }
    assert!(replaced, "the log has no delivery");
    out
}

fn child_action() {
    let selector = std::env::var("SIM_WORLD_DELIVERY_SELECTOR").expect("selector");
    let desired = std::env::var("SIM_WORLD_DELIVERY_DESIRED").expect("desired");
    let record = match std::env::var("SIM_WORLD_DELIVERY_ROOT") {
        Ok(root) => dispatch(&[
            "sim", "deliver", "native", &root, &selector, &desired, SELECTOR, OBSERVED,
        ]),
        Err(_) => dispatch(&["sim", "deliver", "native", &selector, &desired]),
    };
    println!("DELIVERY_RECORD {}", crate::command::render(&record));
}

fn written(root: &Path, selector: &str, desired: &str) -> Datum {
    parse_delivery(&spawn(selector, desired, Some(root)))
}

fn omitted_record(selector: &str, desired: &str) -> Datum {
    parse_delivery(&spawn(selector, desired, None))
}

fn parse_delivery(stdout: &str) -> Datum {
    let (_, rest) = stdout
        .split_once("DELIVERY_RECORD ")
        .unwrap_or_else(|| panic!("missing delivery\n{stdout}"));
    let line = rest.lines().next().unwrap_or(rest).trim();
    crate::deliver::parse_datum(line).unwrap_or_else(|| panic!("unreadable {line}"))
}

fn destination(root: &Path, label: &str, bytes: Option<&[u8]>) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = root.join(format!("lc11-delivery-scope-{label}-{nanos}"));
    fs::create_dir(&dir).expect("destination");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    if let Some(bytes) = bytes {
        fs::write(dir.join(OBSERVED), bytes).expect("body");
    }
    dir
}

fn target_dir() -> PathBuf {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
    fs::create_dir_all(&base).expect("target");
    fs::canonicalize(&base).expect("canonical target")
}

fn dispatch(args: &[&str]) -> Datum {
    let lib = WorldCommandLib::new().expect("world command");
    let argv = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    dispatch_argv(&lib, &argv).unwrap_or_else(|error| panic!("{error}\n{args:?}"))
}

fn dispatch_err(args: &[&str]) -> String {
    let lib = WorldCommandLib::new().expect("world command");
    let argv = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    match dispatch_argv(&lib, &argv) {
        Ok(value) => panic!("refused path returned {}", crate::command::render(&value)),
        Err(error) => error,
    }
}

fn spawn(selector: &str, desired: &str, root: Option<&Path>) -> String {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_DELIVERY_CHILD", "action")
        .env("SIM_WORLD_DELIVERY_SELECTOR", selector)
        .env("SIM_WORLD_DELIVERY_DESIRED", desired)
        .env_remove("SIM_WORLD_NATIVE_DIR")
        .stdin(Stdio::null());
    if let Some(root) = root {
        command.env("SIM_WORLD_DELIVERY_ROOT", root);
    } else {
        command.env_remove("SIM_WORLD_DELIVERY_ROOT");
    }
    let output = command.output().expect("fresh process");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "fresh delivery process failed\n{stdout}\n{stderr}"
    );
    stdout
}

fn first_line(log: &str, prefix: &str) -> String {
    nth_line(log, prefix, 0)
}

fn nth_line(log: &str, prefix: &str, index: usize) -> String {
    log.lines()
        .filter(|line| line.starts_with(prefix))
        .nth(index)
        .unwrap_or_else(|| panic!("missing {prefix} {index}"))
        .to_owned()
}

fn field_text(line: &str, name: &str) -> String {
    let record = crate::deliver::parse_datum(line).unwrap_or_else(|| panic!("unreadable {line}"));
    text(node_fields(&record, "world/succession-v1", line), name)
}

fn node_fields<'a>(record: &'a Datum, tag: &str, rendered: &str) -> &'a [(Symbol, Datum)] {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => fields,
        _ => panic!("expected {tag}\n{rendered}"),
    }
}

fn find<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> &'a Datum {
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        assert!(found.is_none(), "repeated {name}");
        found = Some(value);
    }
    found.unwrap_or_else(|| panic!("missing {name}"))
}

fn text(fields: &[(Symbol, Datum)], name: &str) -> String {
    match find(fields, name) {
        Datum::String(value) => value.clone(),
        Datum::Number(value) => value.canonical.clone(),
        other => panic!("field {name} is {other:?}"),
    }
}

fn bool_text(fields: &[(Symbol, Datum)], name: &str) -> String {
    match find(fields, name) {
        Datum::Bool(value) => value.to_string(),
        other => panic!("field {name} is {other:?}"),
    }
}

struct Remove(PathBuf);

impl Drop for Remove {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
