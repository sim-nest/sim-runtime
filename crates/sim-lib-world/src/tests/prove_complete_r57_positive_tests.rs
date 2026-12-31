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

/// R57_CLOSURE_4 Phase 3: the Phase 2 log.
///
/// Env-gated on `R57_PHASE2_LOG`. A fresh child
/// reproduces every guest-side fact the log's
/// completion needs except build/install
/// provenance: the named land reads, the
/// cleanup hold, the stage-one and cold-stage
/// bonds, and the transfer bond. With those in
/// place the only entries left are the two
/// provenance facts a local test binary
/// cannot discharge - `claim 2 claim-unproved`
/// (the compiled closure of the installed
/// binary, which wrote the log's closure
/// field) and `claim 21 release-missing` (the
/// installed `bin/` layout). The guest capture
/// `prove-complete-4.out` discharges both with
/// domain `LinuxNative` and missing empty.
/// When the env is unset the test claims nothing.
const PHASE2_OCCURRENCE: &str = "e1a26bd3266195f81075284ed1e04cce8a02900951cf9cf2e27bbe1b488e2be8";

fn supplied_phase2_log() -> Option<String> {
    let path = std::env::var_os("R57_PHASE2_LOG")?;
    let bytes = std::fs::read(path).expect("read Phase 2 succession log");
    Some(String::from_utf8(bytes).expect("succession log is utf-8"))
}

fn dispatch_phase2(args: &[&str]) -> sim_kernel::Datum {
    let lib = crate::command::WorldCommandLib::new().expect("world lib");
    let argv: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    crate::command::dispatch_argv(&lib, &argv).expect("dispatch")
}

fn phase2_child(root: &std::path::Path) {
    let _clear = super::ClearRoot;
    // SIM_WORLD_NATIVE_DIR is set by the parent on this child process.
    crate::stage_one::set_stage_observation_root(Some(root.to_path_buf()));
    let log = supplied_phase2_log().expect("child needs the supplied Phase 2 log");
    std::fs::set_permissions(root, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .expect("root mode");
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut record = std::fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(root.join("succession-record"))
        .expect("seed succession record");
    record
        .write_all(log.as_bytes())
        .expect("write succession record");
    // Store the land reads named by the
    // supplied log's land rows. The reads
    // are (head, postimage) pairs; the
    // final log is a prefix of itself.
    let land_read = |index: usize| -> (String, String) {
        let line = log
            .lines()
            .filter(|line| line.starts_with("#(world/land-checkout-v1 "))
            .nth(index)
            .unwrap_or_else(|| panic!("supplied log lacks land row {index}"));
        let field = |name: &str| -> String {
            let key = format!("({name} \"");
            line.split(key.as_str())
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or_else(|| panic!("land row lacks {name}"))
                .to_owned()
        };
        (field("head"), field("postimage-sha256"))
    };
    assert_eq!(
        log.lines()
            .filter(|line| line.starts_with("#(world/land-checkout-v1 "))
            .count(),
        2,
        "supplied log must carry exactly two land rows"
    );
    for index in 0..2 {
        let (head, postimage) = land_read(index);
        crate::completion::retain_land_read(&head, &postimage, Some(&log));
    }
    // Cleanup hold, stage bonds, transfer bond.
    let _ = dispatch_phase2(&["sim", "measure", "hold", PHASE2_OCCURRENCE]);
    // Stage commands issue the refusal bonds
    // recorded_stage / recorded_cold require.
    for kind in ["stage-one", "cold-stage"] {
        let argv: Vec<String> = ["prove", "run", kind, PHASE2_OCCURRENCE]
            .iter()
            .map(|word| (*word).to_owned())
            .collect();
        super::super::super::ProveCommandLib::new()
            .run(&argv)
            .expect("stage command");
    }
    crate::stage_one::installed_transfer::retain(
        PHASE2_OCCURRENCE,
        std::path::Path::new(env!("CARGO")),
    )
    .expect("transfer retain");
    let result = super::run(&super::document(
        &log,
        Some(&crate::stage_evidence::line(PHASE2_OCCURRENCE)),
    ));
    assert_eq!(super::field(&result, "occurrence"), PHASE2_OCCURRENCE);
    // Locally the two provenance entries keep
    // the domain empty; the guest capture
    // discharges them as LinuxNative.
    assert_eq!(super::field(&result, "domain"), "");
    assert_eq!(
        super::field(&result, "missing"),
        "claim 2 claim-unproved\nclaim 21 release-missing",
        "Phase 2 log leaves more than the provenance entries"
    );
    println!("R57_PHASE3_CHILD_OK");
}

#[test]
fn phase2_log_leaves_only_provenance_entries() {
    if std::env::var_os("R57_PHASE3_CHILD").is_some() {
        let root = std::env::var("R57_PHASE3_ROOT").expect("phase3 root");
        phase2_child(std::path::Path::new(&root));
        return;
    }
    let Some(log) = supplied_phase2_log() else {
        return;
    };
    assert_eq!(super::super::succession_id(&log), PHASE2_OCCURRENCE);
    assert_zero_work_passes(&log);
    let root = crate::converge::native_store::private_hold_dir();
    let _clear = super::ClearRoot;
    std::fs::create_dir_all(&root).expect("phase3 root");
    let exe = std::env::current_exe().expect("exe");
    let child = std::process::Command::new(&exe)
        .env("R57_PHASE3_CHILD", "1")
        .env("R57_PHASE3_ROOT", &root)
        .env("SIM_WORLD_NATIVE_DIR", &root)
        .arg("--exact")
        .arg(
            "prove_command::prove_complete::tests::r57_positive::phase2_log_leaves_only_provenance_entries",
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
    assert!(child_out.contains("R57_PHASE3_CHILD_OK"), "{child_out}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn altered_phase2_world_version_refuses_claim_1() {
    let Some(log) = supplied_phase2_log() else {
        return;
    };
    let altered = log.replacen("WORLD_VERSION 0.1.48", "WORLD_VERSION 0.1.47", 1);
    assert_ne!(altered, log);
    let altered_occurrence = super::super::succession_id(&altered);
    let root = std::path::PathBuf::from(format!(
        "{}-r57-phase3-altered",
        crate::converge::native_store::private_hold_dir().display()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("altered root");
    std::fs::set_permissions(&root, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .expect("altered root mode");
    let _clear = super::ClearRoot;
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    crate::stage_one::execute_for(&altered_occurrence).expect("stage one altered");
    let result = super::run(&super::document(
        &altered,
        Some(&crate::stage_evidence::line(&altered_occurrence)),
    ));
    let missing = super::field(&result, "missing");
    assert!(
        missing.lines().any(|entry| entry.starts_with("claim 1 ")),
        "altered WORLD_VERSION did not refuse claim 1: {missing}"
    );
    assert_ne!(super::field(&result, "domain"), "LinuxNative");
    // Unaltered control in the same context:
    // the version bind passes, so claim 1 is
    // not refused in its claim-unproved form.
    let _clear2 = super::ClearRoot;
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    crate::stage_one::execute_for(PHASE2_OCCURRENCE).expect("stage one unaltered");
    let unaltered = super::run(&super::document(
        &log,
        Some(&crate::stage_evidence::line(PHASE2_OCCURRENCE)),
    ));
    assert!(
        !super::field(&unaltered, "missing").contains("claim 1 claim-unproved"),
        "unaltered log refuses the version bind: {}",
        super::field(&unaltered, "missing")
    );
    let _ = std::fs::remove_dir_all(&root);
}
