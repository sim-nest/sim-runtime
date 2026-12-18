// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Two committed originals stay distinct after convergence and landing.
//!
//! Prediction: each writer emits preserve with invokes 5 and native with
//! invokes 0, and both rows name that writer's change. The same counters
//! with the other change are a different record. A submission credits when
//! its succession, convergence, and landing name one original. Substituting
//! the other original's convergence refuses `converge-original` for the
//! submission's own id, and substituting its landing refuses `land-original`
//! for that same id. Each refusal is one direction of the pair.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sim_kernel::Datum;

use crate::command::{WorldCommandLib, dispatch_argv};

const RELEASED: &str = "0e2271ed30b3901ac14ab3c0cba14a45c6b29f775e9ffebfa817bce7c913f5ff";
const REPAIRED: &str = "7061504f79db25198d5131f3691d2bdf8007c9436b1f2ba2a73a905d2bdaf60e";
const TEST: &str = "completion::tests::linux_stage_lines::original_identity::two_committed_originals_refuse_a_substituted_convergence_or_landing";

#[test]
fn two_committed_originals_refuse_a_substituted_convergence_or_landing() {
    if let Ok(role) = std::env::var("SIM_WORLD_ORIGINAL_CHILD") {
        match role.as_str() {
            "converge" => child_converge(),
            "land" => child_land(),
            other => panic!("unknown original child {other}"),
        }
        return;
    }
    refused_change_is_not_a_landing();
    let root = journal_root();
    let released_converge = converge_pair(&root, RELEASED);
    let repaired_converge = converge_pair(&root, REPAIRED);
    let released_land = land_pair(RELEASED);
    let repaired_land = land_pair(REPAIRED);
    assert_original_convergence(RELEASED, &released_converge);
    assert_original_convergence(REPAIRED, &repaired_converge);
    assert_ne!(released_converge, repaired_converge);
    assert_original_landing(RELEASED, &released_land);
    assert_original_landing(REPAIRED, &repaired_land);
    assert_ne!(released_land, repaired_land);

    let own_released = submission(RELEASED, &released_converge, &released_land);
    let own_repaired = submission(REPAIRED, &repaired_converge, &repaired_land);
    assert_credit(&judge(&own_released));
    assert_credit(&judge(&own_repaired));
    assert_converge_refusal(
        RELEASED,
        &judge(&submission(RELEASED, &repaired_converge, &released_land)),
    );
    assert_converge_refusal(
        REPAIRED,
        &judge(&submission(REPAIRED, &released_converge, &repaired_land)),
    );
    assert_land_refusal(
        RELEASED,
        &judge(&submission(RELEASED, &released_converge, &repaired_land)),
    );
    assert_land_refusal(
        REPAIRED,
        &judge(&submission(REPAIRED, &repaired_converge, &released_land)),
    );
    let _ = fs::remove_dir_all(&root);
}

fn refused_change_is_not_a_landing() {
    let record = dispatch(&[
        "sim",
        "land",
        "checkout",
        "lc11-original-missing",
        "not-a-change",
    ]);
    let rendered = crate::command::render(&record);
    assert_eq!(
        field(&rendered, "reason"),
        "native-unretained",
        "{rendered}"
    );
    assert!(
        !rendered.contains("land-checkout-v1"),
        "an invalid change landed\n{rendered}"
    );
}

fn assert_original_convergence(change: &str, pair: &[String; 2]) {
    assert_eq!(field(&pair[0], "case"), "preserve", "{}", pair[0]);
    assert_eq!(field(&pair[0], "invokes"), "5", "{}", pair[0]);
    assert_eq!(field(&pair[0], "change"), change, "{}", pair[0]);
    assert_eq!(field(&pair[1], "case"), "native", "{}", pair[1]);
    assert_eq!(field(&pair[1], "invokes"), "0", "{}", pair[1]);
    assert_eq!(field(&pair[1], "effects"), "0", "{}", pair[1]);
    assert_eq!(field(&pair[1], "change"), change, "{}", pair[1]);
}

fn assert_original_landing(change: &str, pair: &[String; 2]) {
    assert_eq!(field(&pair[0], "reason"), "landed", "{}", pair[0]);
    assert_eq!(field(&pair[0], "writes"), "1", "{}", pair[0]);
    assert_eq!(field(&pair[0], "change"), change, "{}", pair[0]);
    assert_eq!(field(&pair[1], "reason"), "already-landed", "{}", pair[1]);
    assert_eq!(field(&pair[1], "writes"), "0", "{}", pair[1]);
    assert_eq!(field(&pair[1], "change"), change, "{}", pair[1]);
    assert_eq!(field(&pair[0], "head"), field(&pair[1], "head"));
    assert_eq!(
        field(&pair[0], "postimage-sha256"),
        field(&pair[1], "postimage-sha256")
    );
}

fn assert_credit(line: &str) {
    assert!(line.starts_with("CREDIT "), "{line}");
    assert!(!line.contains("converge-original:"), "{line}");
    assert!(!line.contains("land-original:"), "{line}");
}

fn assert_converge_refusal(change: &str, line: &str) {
    let reasons = refusal_reasons(line);
    assert!(
        reasons
            .iter()
            .any(|reason| reason == &format!("converge-original:{change}")),
        "{line}"
    );
    assert!(
        reasons
            .iter()
            .all(|reason| !reason.starts_with("land-original:")),
        "{line}"
    );
}

fn assert_land_refusal(change: &str, line: &str) {
    let reasons = refusal_reasons(line);
    assert!(
        reasons
            .iter()
            .any(|reason| reason == &format!("land-original:{change}")),
        "{line}"
    );
    assert!(
        reasons
            .iter()
            .all(|reason| !reason.starts_with("converge-original:")),
        "{line}"
    );
}

fn refusal_reasons(line: &str) -> Vec<String> {
    let rest = line
        .strip_prefix("REFUSE ")
        .unwrap_or_else(|| panic!("expected a refusal\n{line}"));
    rest.split('|').map(str::to_owned).collect()
}

fn judge(log: &str) -> String {
    let mut inputs = super::inputs_for(log);
    inputs.1.artifacts[0].postimage =
        first_field(log, "#(world/land-checkout-v1 ", "postimage-sha256");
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

fn submission(change: &str, converge: &[String; 2], land: &[String; 2]) -> String {
    let mut log = super::super::linux_native_tests::succession_log(true);
    let fixture = first_field(&log, "#(world/succession-v1 ", "change-id");
    assert_ne!(fixture, change, "the fixture already is this original");
    log = log.replace(&fixture, change);
    log = replace_lines(&log, "#(world/converge-v1 ", converge);
    replace_lines(&log, "#(world/land-checkout-v1 ", land)
}

fn replace_lines(log: &str, prefix: &str, lines: &[String; 2]) -> String {
    let mut replaced = 0;
    let mut out = String::new();
    for line in log.lines() {
        if replaced < 2 && line.starts_with(prefix) {
            out.push_str(&lines[replaced]);
            replaced += 1;
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    assert_eq!(replaced, 2, "the log did not contain two {prefix} rows");
    out
}

fn first_field(log: &str, prefix: &str, name: &str) -> String {
    let line = log
        .lines()
        .find(|line| line.starts_with(prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"));
    field(line, name)
}

fn field(line: &str, name: &str) -> String {
    let record = crate::deliver::parse_datum(line).unwrap_or_else(|| panic!("unreadable {line}"));
    let Datum::Node { fields, .. } = &record else {
        panic!("not a record {line}");
    };
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        assert!(found.is_none(), "repeated {name} in {line}");
        found = Some(value);
    }
    match found {
        Some(Datum::String(value)) => value.clone(),
        Some(Datum::Number(value)) => value.canonical.clone(),
        _ => panic!("missing {name} in {line}"),
    }
}

fn converge_pair(root: &Path, change: &str) -> [String; 2] {
    let dir = root.join(change);
    fs::create_dir(&dir).expect("converge journal");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    let stdout = spawn("converge", change, Some(&dir));
    [
        marker(&stdout, "ORIGINAL_PRESERVE "),
        marker(&stdout, "ORIGINAL_NATIVE "),
    ]
}

fn land_pair(change: &str) -> [String; 2] {
    let stdout = spawn("land", change, None);
    [
        marker(&stdout, "ORIGINAL_LAND1 "),
        marker(&stdout, "ORIGINAL_LAND2 "),
    ]
}

fn child_converge() {
    let change = std::env::var("SIM_WORLD_ORIGINAL_CHANGE").expect("change");
    let preserved = dispatch(&["sim", "converge", "preserve", &change]);
    let native = dispatch(&["sim", "converge", "native", &change]);
    println!("ORIGINAL_PRESERVE {}", crate::command::render(&preserved));
    println!("ORIGINAL_NATIVE {}", crate::command::render(&native));
}

fn child_land() {
    let change = std::env::var("SIM_WORLD_ORIGINAL_CHANGE").expect("change");
    let root = prepare_checkout(&change);
    let _remove = Remove(root.parent().expect("checkout parent").to_path_buf());
    let path = root.display().to_string();
    let first = dispatch(&["sim", "land", "checkout", &path, &change]);
    let second = dispatch(&["sim", "land", "checkout", &path, &change]);
    println!("ORIGINAL_LAND1 {}", crate::command::render(&first));
    println!("ORIGINAL_LAND2 {}", crate::command::render(&second));
}

fn target_dir() -> PathBuf {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
    fs::create_dir_all(&base).expect("target");
    fs::canonicalize(&base).expect("canonical target")
}

fn prepare_checkout(change: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let parent = target_dir().join(format!("lc11-original-land-{}-{nanos}", &change[..8]));
    let _ = fs::remove_dir_all(&parent);
    let root = parent.join("checkout");
    let provisioned = dispatch(&["sim", "land", "provision", &root.display().to_string()]);
    let rendered = crate::command::render(&provisioned);
    assert_eq!(field(&rendered, "reason"), "provisioned", "{rendered}");
    fs::create_dir_all(root.join("src")).expect("src");
    git(&root, &["init", "-b", "main"]);
    git(&root, &["config", "user.email", "bo@idipsum.se"]);
    git(&root, &["config", "user.name", "Bo Herlin"]);
    fs::write(root.join("src/a.txt"), b"a\nb\nc\n").expect("base");
    git(&root, &["add", "src/a.txt"]);
    git(&root, &["commit", "-m", "base"]);
    fs::write(root.join("dirt.txt"), b"keep\n").expect("dirt");
    fs::create_dir(root.join("generated")).expect("generated");
    fs::write(root.join("generated/out.txt"), b"gen\n").expect("generated file");
    fs::write(root.join("src/a.txt"), b"A\nb\nc\n").expect("foreign");
    root
}

fn journal_root() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let base = target_dir().join("lc11-original-identity");
    fs::create_dir_all(&base).expect("identity base");
    let dir = base.join(format!("run-{nanos}"));
    fs::create_dir(&dir).expect("journal root");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("mode");
    dir
}

fn dispatch(args: &[&str]) -> Datum {
    let lib = WorldCommandLib::new().expect("world command");
    let argv = args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    dispatch_argv(&lib, &argv).unwrap_or_else(|error| panic!("{error}\n{args:?}"))
}

fn spawn(role: &str, change: &str, native_dir: Option<&Path>) -> String {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command
        .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env("SIM_WORLD_ORIGINAL_CHILD", role)
        .env("SIM_WORLD_ORIGINAL_CHANGE", change)
        .stdin(Stdio::null());
    match native_dir {
        Some(dir) => {
            command.env("SIM_WORLD_NATIVE_DIR", dir);
        }
        None => {
            command.env_remove("SIM_WORLD_NATIVE_DIR");
        }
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

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("-c")
        .arg("commit.gpgsign=false")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "{args:?} {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

struct Remove(PathBuf);

impl Drop for Remove {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
