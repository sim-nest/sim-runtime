// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Installed completion takes the retained decision through the public commands.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{ProveCommandLib, WorldCommandLib};
use sim_kernel::Datum;

struct Fixture(PathBuf, PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        crate::stage_one::set_stage_observation_root(None);
        let _ = std::fs::remove_dir_all(&self.0);
        super::retire(&self.1);
    }
}

fn prove(args: &[&str]) -> Datum {
    ProveCommandLib::new()
        .run(&args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>())
        .expect("prove command")
}

fn retain(occurrence: &str, cargo: &str) -> Result<Datum, crate::WorldError> {
    WorldCommandLib::new()?.run(&[
        "world".into(),
        "transfer".into(),
        "retain".into(),
        occurrence.into(),
        cargo.into(),
    ])
}

fn complete(log: &str) -> String {
    let document = format!("sim-world-completion-evidence-v1\nsuccession\n{log}.\n");
    let answer = prove(&["prove", "complete", &document]);
    assert_eq!(super::text(&answer, "domain"), "");
    super::text(&answer, "missing")
}

fn check_in_child(root: &Path) {
    let result = Command::new(std::env::current_exe().expect("harness"))
        .args([
            "--exact",
            &format!(
                "{}::retained_roles_follow_the_installed_occurrence",
                module_path!().split_once("::").unwrap().1
            ),
        ])
        .env("SIM_TEST_TRANSFER_REOPEN", root)
        .arg("--nocapture")
        .output()
        .expect("fresh harness");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("FRESH_TRANSFER_REOPENED"));
}

#[test]
fn retained_roles_follow_the_installed_occurrence() {
    if let Some(root) = std::env::var_os("SIM_TEST_TRANSFER_REOPEN") {
        crate::stage_one::set_stage_observation_root(Some(root.into()));
        let log = crate::stage_one::read_succession().expect("durable succession");
        let missing = complete(&log);
        assert!(!missing.contains("claim 22 transfer-missing"), "{missing}");
        assert!(missing.contains("claim 21 release-missing"), "{missing}");
        println!("FRESH_TRANSFER_REOPENED");
        return;
    }
    let root = crate::converge::native_store::private_hold_dir();
    let repo = super::repo("transfer");
    let _fixture = Fixture(root.clone(), repo.clone());
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    assert!(crate::stage_one::begin_succession());
    assert!(
        retain(&"a".repeat(64), env!("CARGO"))
            .unwrap_err()
            .to_string()
            .contains("transfer-occurrence")
    );
    let edit = super::super::drive::intent_token("a\nb\nc\n", "a\nb\nC\n");
    let export = format!(
        "export world/succession-export-v1\npackage sim-lib-world {} registry\nlinux native\nproject alpha\ninput provider/widget observed widget-body\n",
        env!("CARGO_PKG_VERSION")
    );
    let succession = crate::succeed::run(
        &export,
        &format!("file-1 alpha provider/edit observed {edit}"),
    )
    .expect("succession");
    let seed = crate::stage_one::publish_succession(&succession).expect("seed log");
    assert!(
        retain(&crate::succeed::occurrence_of(&seed), env!("CARGO"))
            .unwrap_err()
            .to_string()
            .contains("transfer-git")
    );
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    let landed = super::land(&repo);
    assert_eq!(super::tag(&landed), "world/land-checkout-v1");
    let log = crate::stage_one::read_succession().expect("landed log");
    let occurrence = crate::succeed::occurrence_of(&log);
    assert!(
        retain(&occurrence, env!("CARGO"))
            .unwrap_err()
            .to_string()
            .contains("transfer-validation")
    );
    prove(&["prove", "run", "stage-one", &occurrence]);
    let first = complete(&log);
    assert!(!first.contains("claim 21 claim-unproved"), "{first}");
    assert!(first.contains("claim 22 claim-unproved"), "{first}");
    assert!(first.contains("claim 22 transfer-missing"), "{first}");
    prove(&["prove", "run", "cold-stage", &occurrence]);
    let before = complete(&log);
    assert_eq!(crate::stage_one::read_succession().as_ref(), Some(&log));
    for claim in [21, 22, 23, 24] {
        assert!(
            !before.contains(&format!("claim {claim} claim-unproved")),
            "{before}"
        );
    }
    assert!(before.contains("claim 22 transfer-missing"), "{before}");
    let other_tool = root.join("other-cargo");
    let file = std::fs::File::create(&other_tool).expect("other executable");
    file.set_len(std::fs::metadata(env!("CARGO")).expect("Cargo").len())
        .expect("same length");
    file.set_permissions(std::fs::Permissions::from_mode(0o700))
        .expect("mode");
    drop(file);
    assert!(
        retain(&occurrence, other_tool.to_str().unwrap())
            .unwrap_err()
            .to_string()
            .contains("transfer-cargo")
    );
    assert!(
        retain(&occurrence, "/dev/null")
            .unwrap_err()
            .to_string()
            .contains("transfer-cargo")
    );
    let retained = retain(&occurrence, env!("CARGO")).expect("ordinary roles");
    assert_eq!(super::tag(&retained), "world/retained-transfer-v1");
    let pairs = crate::stage_one::recorded_pairs().len();
    assert_eq!(retain(&occurrence, env!("CARGO")).expect("reuse"), retained);
    assert_eq!(crate::stage_one::recorded_pairs().len(), pairs);
    check_in_child(&root);
    std::fs::remove_file(root.join("land-reads")).expect("remove the owner's postimage");
    let after = complete(&log);
    assert!(after.contains("claim 22 transfer-missing"), "{after}");
}
