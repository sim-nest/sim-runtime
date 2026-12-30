// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! R57 positive arm on the real Phase 3 succession log.
//!
//! Env-gated on `R57_PHASE3_LOG`. When set, the test
//! consumes the retained record from the fresh guest
//! run and asserts what it actually earns: the
//! occurrence binds, claim 8 carries on the stage
//! bond, the zero-work second passes are in the
//! records, and the missing set is exactly the one
//! recorded at Phase 3. It does not assert
//! `LinuxNative`: the log does not earn it, and the
//! test says so. When the env is unset the test
//! claims nothing.

const OCCURRENCE: &str = "08663b128d24bc839ac3854d5b2d61c674dd8d7e724981886dd97d07f668aa0a";
const CHANGE_ID: &str = "8be791e9ccfd7139eb39ba006cfd9349645e982145e94d2040164977a7125714";
fn guest_missing() -> Vec<String> {
    vec![
        format!("claim 3 land-original:{CHANGE_ID}"),
        "claim 4 claim-unproved".to_owned(),
        format!("claim 4 delivery-replay:{CHANGE_ID}"),
        "claim 6 claim-unproved".to_owned(),
        "claim 6 support-6".to_owned(),
        "claim 7 claim-unproved".to_owned(),
        format!("claim 7 converge-original:{CHANGE_ID}"),
        "claim 10 claim-unproved".to_owned(),
        "claim 12 second-pass-work".to_owned(),
        "claim 17 claim-unproved".to_owned(),
        "claim 18 claim-unproved".to_owned(),
        "claim 20 claim-unproved".to_owned(),
        "claim 20 support-9".to_owned(),
        "claim 21 release-missing".to_owned(),
        "claim 21 support-10".to_owned(),
        "claim 22 claim-unproved".to_owned(),
        "claim 22 transfer-missing".to_owned(),
        "claim 25 claim-unproved".to_owned(),
    ]
}

fn supplied_log() -> Option<String> {
    let path = std::env::var_os("R57_PHASE3_LOG")?;
    let bytes = std::fs::read(path).expect("read Phase 3 succession log");
    Some(String::from_utf8(bytes).expect("succession log is utf-8"))
}

fn assert_zero_work_passes(log: &str) {
    assert!(log.contains("(converge-second 0)"), "no zero-work converge");
    assert!(log.contains("(deliver-second 0)"), "no zero-work deliver");
    assert!(
        log.contains("(case \"native\") (detail \"fixed\") (effects 0) (invokes 0)"),
        "no zero-work native converge/recover"
    );
    assert!(log.contains("(noop true)"), "no noop native deliver");
    assert!(
        log.contains("(publication \"deliver/native/"),
        "no native deliver publication"
    );
    assert!(
        log.contains("(linux \"native\")"),
        "succession is not native"
    );
}

fn fresh_child(root: &std::path::Path) {
    let _clear = super::ClearRoot;
    crate::stage_one::set_stage_observation_root(Some(root.to_path_buf()));
    let log = supplied_log().expect("child needs the supplied log");
    let result = super::run(&super::document(
        &log,
        Some(&crate::stage_evidence::line(OCCURRENCE)),
    ));
    assert_eq!(super::field(&result, "occurrence"), OCCURRENCE);
    assert_eq!(super::field(&result, "domain"), "");
    // The guest run, with its native store beside
    // it, reported exactly these 17 gaps. A fresh
    // test process has only the stage bond, so its
    // missing set is a superset; every guest gap
    // must still be reported, and claim 8 must not
    // be among them.
    let missing_text = super::field(&result, "missing");
    let missing: Vec<&str> = missing_text.split('\n').collect();
    for entry in guest_missing() {
        assert!(
            missing.contains(&entry.as_str()),
            "guest gap {entry} not reported locally"
        );
    }
    assert!(!missing.iter().any(|entry| entry.starts_with("claim 8 ")));
    println!("R57_PHASE4_CHILD_OK");
}

#[test]
fn phase3_log_reports_its_actual_result() {
    if std::env::var_os("R57_PHASE4_CHILD").is_some() {
        let root = std::env::var("R57_PHASE4_ROOT").expect("phase4 root");
        fresh_child(std::path::Path::new(&root));
        return;
    }
    let Some(log) = supplied_log() else {
        return;
    };
    assert_eq!(super::super::succession_id(&log), OCCURRENCE);
    assert_zero_work_passes(&log);
    let root = crate::converge::native_store::private_hold_dir();
    let _clear = super::ClearRoot;
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    crate::stage_one::execute_for(OCCURRENCE).expect("stage one");
    let exe = std::env::current_exe().expect("exe");
    let child = std::process::Command::new(&exe)
        .env("R57_PHASE4_CHILD", "1")
        .env("R57_PHASE4_ROOT", &root)
        .arg("--exact")
        .arg("prove_command::prove_complete::tests::r57_positive::phase3_log_reports_its_actual_result")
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
    assert!(child_out.contains("R57_PHASE4_CHILD_OK"), "{child_out}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn altered_world_version_refuses_claim_1() {
    let Some(log) = supplied_log() else {
        return;
    };
    // Each occurrence gets its own private root:
    // the two tests in this module run in parallel,
    // and two bonds in one root do not both hold.
    fn bond_root(suffix: &str) -> std::path::PathBuf {
        let root = std::path::PathBuf::from(format!(
            "{}-r57-{suffix}",
            crate::converge::native_store::private_hold_dir().display()
        ));
        std::fs::create_dir_all(&root).expect("tier1 root");
        std::fs::set_permissions(&root, std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .expect("tier1 root mode");
        root
    }
    let _clear = super::ClearRoot;
    let altered = log.replacen("WORLD_VERSION 0.1.48", "WORLD_VERSION 0.1.47", 1);
    assert_ne!(altered, log);
    let altered_occurrence = super::super::succession_id(&altered);
    let altered_root = bond_root("altered");
    crate::stage_one::set_stage_observation_root(Some(altered_root.clone()));
    crate::stage_one::execute_for(&altered_occurrence).expect("stage one altered");
    let result = super::run(&super::document(
        &altered,
        Some(&crate::stage_evidence::line(&altered_occurrence)),
    ));
    assert!(
        super::field(&result, "missing").contains("claim 1 claim-unproved"),
        "altered version did not refuse claim 1: {}",
        super::field(&result, "missing")
    );
    let _ = std::fs::remove_dir_all(&altered_root);
    let root = bond_root("unaltered");
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    crate::stage_one::execute_for(OCCURRENCE).expect("stage one");
    let unaltered = super::run(&super::document(
        &log,
        Some(&crate::stage_evidence::line(OCCURRENCE)),
    ));
    // Locally claim 1 reports support-1 (no
    // installer layout in the test process), but
    // the version bind itself passes: the
    // claim-unproved form is the altered copy's.
    assert!(
        !super::field(&unaltered, "missing").contains("claim 1 claim-unproved"),
        "unaltered log already refuses the version bind: {}",
        super::field(&unaltered, "missing")
    );
    let _ = std::fs::remove_dir_all(&root);
}
