// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! R57 installed-exit refusal discrimination.
//!
//! The parent commits the stage bond for each
//! occurrence against the expected run head, then a
//! fresh child process recovers the bond cold through
//! `prove complete`. A portable log keeps its
//! second-pass work and a foreign-origin log keeps
//! support-1: neither answers `LinuxNative` in that
//! exit. The positive `LinuxNative` answer through
//! `prove complete` needs a complete native succession
//! log from a real World run and a published
//! installation; both are absent at this cut, so the
//! positive arm is recorded blocked, not asserted.

const POSTIMAGE: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
const HEAD: &str = "e178aeacff702e626af81f3e92f9bd7facd17b2a";
const NATIVE_SELECTION: &str = "drift9a bramble provider/marker observed marker-next";
const CHANGE_ID: &str = "e6fd7b2628f1ec1fdc643e42ce0b43cfa29426a3debfdf67aa4222c46f8d02ce";

fn fixture_log(native: bool, origin: &str) -> String {
    let (linux, succession, closed) = if native {
        ("native", "native", "linux")
    } else {
        ("absent", "portable", "portable")
    };
    let (second_case, second_invokes, realization, noop) = if native {
        ("native", 0, "native", "true")
    } else {
        ("preserve", 5, "model", "false")
    };
    let specimen = if native {
        String::new()
    } else {
        "#(world/fresh-gap-v1 (effects 0) (reason \"construction-specimen\") (resident true) (seal \"unclaimed\") (subprocesses 0))\n".to_owned()
    };
    let (recover_case, recover_second) = if native { ("native", 0) } else { ("stop", 8) };
    let replay_change = CHANGE_ID;
    let begin = format!(
        "project bramble; package {} {} registry",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    );
    let version = env!("CARGO_PKG_VERSION");
    format!(
        "\
WORLD_VERSION {version}
#(world/land-checkout-gap-v1 (case \"checkout\") (evidence \"\") (head \"\") (reason \"provisioned\") (writes 0))
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{POSTIMAGE}\") (reason \"landed\") (writes 1) (change \"{CHANGE_ID}\"))
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{POSTIMAGE}\") (reason \"already-landed\") (writes 0) (change \"{CHANGE_ID}\"))
#(world/succession-v1 (begin \"{begin}\") (change \"drift9a\") (change-id \"{CHANGE_ID}\") (closed \"{closed}\") (converge-second 0) (deliver-second 0) (effects 0) (holds 0) (linux \"{linux}\") (origin \"{origin}\") (project \"bramble\") (recovery \"match\") (resident true) (subprocesses 0) (selection \"{NATIVE_SELECTION}\"))
#(world/succession-v1 (begin \"{begin}\") (change \"drift9a\") (change-id \"{CHANGE_ID}\") (closed \"{closed}\") (converge-second 0) (deliver-second 0) (effects 0) (holds 0) (linux \"{linux}\") (origin \"{origin}\") (project \"bramble\") (recovery \"match\") (resident true) (subprocesses 0) (selection \"{NATIVE_SELECTION}\"))
#(world/fresh-v1 (change \"drift9a\") (effects 0) (linux \"{linux}\") (project \"bramble\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"{succession}\") (recovered \"drift9a\") (compared \"{NATIVE_SELECTION}\"))
#(world/fresh-v1 (change \"drift9a\") (effects 0) (linux \"{linux}\") (project \"bramble\") (resident true) (seal \"unclaimed\") (subprocesses 0) (succession \"{succession}\") (recovered \"drift9a\") (compared \"{NATIVE_SELECTION}\"))
{specimen}\
#(world/converge-v1 (case \"preserve\") (effects 0) (invokes 5) (resident true) (subprocesses 0) (change \"{CHANGE_ID}\"))
#(world/converge-v1 (case \"{second_case}\") (effects 0) (invokes {second_invokes}) (resident true) (subprocesses 0) (change \"{CHANGE_ID}\"))
#(world/deliver-v1 (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop false) (realization \"native\") (resident true) (subprocesses 0))
#(world/deliver-v1 (change \"{replay_change}\") (disclosure \"policy/no-v3-disclosure\") (effects 0) (noop {noop}) (publication \"deliver/native/{replay_change}\") (realization \"{realization}\") (resident true) (subprocesses 0))
#(world/recover-v1 (case \"stop\") (effects 0) (invokes 8) (resident true) (subprocesses 0))
#(world/recover-v1 (case \"{recover_case}\") (effects 0) (invokes {recover_second}) (resident true) (subprocesses 0))
"
    )
}

fn fresh_child(root: &std::path::Path) {
    let _clear = super::ClearRoot;
    crate::stage_one::set_stage_observation_root(Some(root.to_path_buf()));
    let portable = super::run(&super::document(&fixture_log(false, "registry"), None));
    assert_ne!(super::field(&portable, "domain"), "LinuxNative");
    assert!(
        super::field(&portable, "missing").contains("second-pass-work"),
        "portable log sealed: {}",
        super::field(&portable, "missing")
    );
    let foreign = super::run(&super::document(&fixture_log(true, "local"), None));
    assert_ne!(super::field(&foreign, "domain"), "LinuxNative");
    assert!(
        super::field(&foreign, "missing").contains("support-1"),
        "foreign origin sealed: {}",
        super::field(&foreign, "missing")
    );
    println!(
        "R57_PORTABLE_MISSING {}",
        super::field(&portable, "missing")
    );
    println!("R57_FOREIGN_MISSING {}", super::field(&foreign, "missing"));
    println!("R57_CHILD_OK");
}

#[test]
fn installed_exit_refuses_portable_and_foreign_logs() {
    if std::env::var_os("LC11_R57_CHILD").is_some() {
        let root = std::env::var("LC11_R57_ROOT").expect("r57 root");
        fresh_child(std::path::Path::new(&root));
        return;
    }
    // Prediction, written before the run: the parent
    // commits the stage bond for each occurrence. A
    // fresh process recovers both bonds cold and
    // refuses the portable log on second-pass work
    // and the foreign-origin log on support-1.
    let root = crate::converge::native_store::private_hold_dir();
    let _clear = super::ClearRoot;
    crate::stage_one::set_stage_observation_root(Some(root.clone()));
    for (native, origin) in [(false, "registry"), (true, "local")] {
        let occurrence = super::super::succession_id(&fixture_log(native, origin));
        crate::stage_one::execute_for(&occurrence).expect("stage one");
    }
    crate::stage_one::copied_prediction_is_refused("affected conclusion/01").expect("copied");
    crate::stage_one::same_role_is_refused().expect("roles");
    crate::stage_one::unreviewed_freeze_is_refused().expect("freeze");
    crate::stage_one::short_bound_is_refused(10_000, 9_499, 7_000).expect("short bound");
    crate::stage_one::swapped_set_is_refused().expect("swapped");
    let exe = std::env::current_exe().expect("exe");
    let child = std::process::Command::new(&exe)
        .env("LC11_R57_CHILD", "1")
        .env("LC11_R57_ROOT", &root)
        .arg("--exact")
        .arg("prove_command::prove_complete::tests::r57::installed_exit_refuses_portable_and_foreign_logs")
        .arg("--nocapture")
        .output()
        .expect("fresh process");
    let child_out = String::from_utf8_lossy(&child.stdout);
    let child_err = String::from_utf8_lossy(&child.stderr);
    assert!(
        child.status.success(),
        "fresh process status {status}\n{child_out}\n{child_err}",
        status = child.status
    );
    assert!(child_out.contains("R57_CHILD_OK"), "{child_out}");
    let _ = std::fs::remove_dir_all(&root);
}
