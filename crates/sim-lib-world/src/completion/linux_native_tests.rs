// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::{LinuxBoundary, SealDomain, derive_completion, native_bundle_from_log};
use super::proved;

const POSTIMAGE: &str = "627ab6a6aac99d0c41db06576428a6855fba130dd8398c48bd1473141ae293e5";
const HEAD: &str = "e178aeacff702e626af81f3e92f9bd7facd17b2a";
const NATIVE_SELECTION: &str = "drift9a bramble provider/marker observed marker-next";
const CHANGE_ID: &str = "e6fd7b2628f1ec1fdc643e42ce0b43cfa29426a3debfdf67aa4222c46f8d02ce";

pub(super) fn succession_log(native: bool) -> String {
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
    format!(
        "\
WORLD_VERSION 0.1.32
#(world/land-checkout-gap-v1 (case \"checkout\") (evidence \"\") (head \"\") (reason \"provisioned\") (writes 0))
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{POSTIMAGE}\") (reason \"landed\") (writes 1) (change \"{CHANGE_ID}\"))
#(world/land-checkout-v1 (head \"{HEAD}\") (postimage-sha256 \"{POSTIMAGE}\") (reason \"already-landed\") (writes 0) (change \"{CHANGE_ID}\"))
#(world/succession-v1 (change \"drift9a\") (change-id \"{CHANGE_ID}\") (closed \"{closed}\") (converge-second 0) (deliver-second 0) (effects 0) (holds 0) (linux \"{linux}\") (origin \"registry\") (recovery \"match\") (resident true) (subprocesses 0) (selection \"{NATIVE_SELECTION}\"))
#(world/succession-v1 (change \"drift9a\") (change-id \"{CHANGE_ID}\") (closed \"{closed}\") (converge-second 0) (deliver-second 0) (effects 0) (holds 0) (linux \"{linux}\") (origin \"registry\") (recovery \"match\") (resident true) (subprocesses 0) (selection \"{NATIVE_SELECTION}\"))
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

pub(super) fn native_inputs(
    log: &str,
) -> (
    super::super::SelectedRoadmap,
    super::super::RebuiltExecution,
    super::super::EvidenceCatalog,
    super::super::CheckerCatalog,
    Vec<super::super::AuthorityTransfer>,
) {
    let mut inputs = proved();
    inputs.2.fresh = native_bundle_from_log(log).expect("bundle");
    inputs.0.human_selection = NATIVE_SELECTION.to_owned();
    (inputs.1.replay_digest, inputs.2.replay_digest) =
        super::super::replay_inputs(&inputs.2.fresh).unwrap_or_default();
    inputs.2.linux = LinuxBoundary::Native;
    inputs.1.artifacts[0].postimage = POSTIMAGE.to_owned();
    inputs.4[0].scope = "linux".to_owned();
    inputs
}

fn insert_before(log: &str, prefix: &str, line: &str) -> String {
    let marker = log
        .lines()
        .find(|item| item.starts_with(prefix))
        .unwrap_or_else(|| panic!("missing {prefix}"));
    log.replacen(marker, &format!("{line}\n{marker}"), 1)
}

fn reasons(log: &str) -> Vec<String> {
    let inputs = native_inputs(log);
    match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => vec![format!("ok {:?}", seal.domain)],
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect(),
    }
}

#[test]
fn the_retained_guest_log_is_not_a_native_seal() {
    let found = reasons(&succession_log(false));
    for reason in [
        "linux-absent",
        "construction-specimen",
        "model-seal",
        "second-pass-work",
        "repeated-action",
        "support-10",
    ] {
        assert!(found.iter().any(|item| item == reason), "{found:?}");
    }
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn the_qualified_native_log_derives_only_the_linux_domain() {
    let inputs = super::linux_stage_lines::qualified_inputs();
    let seal = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect("qualified native observation");
    let again = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect("qualified native observation");
    assert_eq!(seal, again);
    assert_eq!(seal.domain, SealDomain::LinuxNative);
    assert_eq!(seal.linux_supports(), Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
    assert_ne!(seal.domain, SealDomain::PortableClosed);
    assert_eq!(seal.claims.len(), 25);
    assert_eq!(seal.checker_receipts.len(), 25);
    assert!(!seal.digest.value.is_empty());
}

#[test]
fn a_changed_evidence_identity_changes_the_native_digest() {
    let inputs = super::linux_stage_lines::qualified_inputs();
    let sealed = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect("qualified native observation");
    let mut changed = inputs;
    changed.2.id.value = "evidence-set-2".to_owned();
    let next = derive_completion(&changed.0, &changed.1, &changed.2, &changed.3, &changed.4)
        .expect("changed evidence identity");
    assert_ne!(sealed.digest, next.digest);
    assert_eq!(next.evidence.value, "evidence-set-2");
    assert_eq!(next.linux_supports(), Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
}

#[test]
fn a_model_second_pass_stays_a_gap_on_an_otherwise_native_log() {
    let mut log = succession_log(true);
    log = log.replacen(
        "(case \"native\") (effects 0) (invokes 0)",
        "(case \"preserve\") (effects 0) (invokes 5)",
        1,
    );
    let found = reasons(&log);
    assert!(found.iter().any(|item| item == "model-seal"), "{found:?}");
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn two_zero_work_passes_do_not_qualify() {
    let mut log = succession_log(true);
    log = log.replacen(
        "(case \"preserve\") (effects 0) (invokes 5)",
        "(case \"native\") (effects 0) (invokes 0)",
        1,
    );
    log = log.replacen("(invokes 8)", "(invokes 0)", 1);
    let found = reasons(&log);
    assert!(found.iter().any(|item| item == "model-seal"), "{found:?}");
    assert!(
        found.iter().any(|item| item == "repeated-action"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_missing_first_invoke_count_does_not_seal() {
    let mut log = succession_log(true);
    log = log.replacen(
        "(case \"preserve\") (effects 0) (invokes 5)",
        "(case \"preserve\") (effects 0)",
        1,
    );
    log = log.replacen(
        "(case \"stop\") (effects 0) (invokes 8)",
        "(case \"stop\") (effects 0)",
        1,
    );
    let found = reasons(&log);
    assert!(
        found.iter().any(|item| item == "second-pass-work"),
        "{found:?}"
    );
    assert!(
        found.iter().any(|item| item == "repeated-action"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_succession_change_must_match_the_fresh_records() {
    let log = succession_log(true).replacen(
        "#(world/succession-v1 (change \"drift9a\")",
        "#(world/succession-v1 (change \"shade-1\")",
        1,
    );
    let found = reasons(&log);
    assert!(
        found.iter().any(|item| item == "construction-specimen"),
        "{found:?}"
    );
    assert!(found.iter().any(|item| item == "support-10"), "{found:?}");
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_failed_command_before_the_pair_does_not_seal() {
    let converge_gap = crate::converge::run("invented").expect("converge command");
    let recover_gap = crate::recover::run("invented").expect("recover command");
    let converge_line = crate::command_steps::render(&converge_gap);
    let recover_line = crate::command_steps::render(&recover_gap);
    assert!(converge_line.contains("converge-gap-v1"), "{converge_line}");
    assert!(recover_line.contains("recover-gap-v1"), "{recover_line}");
    assert!(!converge_line.contains('\n') && !recover_line.contains('\n'));
    let log = insert_before(&succession_log(true), "#(world/converge-v1", &converge_line);
    let log = insert_before(&log, "#(world/recover-v1", &recover_line);
    let found = reasons(&log);
    assert!(
        found.iter().any(|item| item == "second-pass-work"),
        "{found:?}"
    );
    assert!(
        found.iter().any(|item| item == "repeated-action"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_failed_fresh_before_the_pair_does_not_seal() {
    let export = "\
export world/succession-export-v1
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project bramble
input provider/widget observed widget-body
input remote/hostile uncertain -
";
    let gap = crate::fresh::run(
        export,
        "drift9a bramble provider/marker observed marker-next",
    )
    .expect("fresh command");
    let line = crate::command_steps::render(&gap);
    assert!(line.contains("fresh-gap-v1"), "{line}");
    assert!(line.contains("succession-open"), "{line}");
    assert!(!line.contains('\n'), "{line}");
    let log = insert_before(&succession_log(true), "#(world/fresh-v1", &line);
    let found = reasons(&log);
    assert!(found.iter().any(|item| item == "support-10"), "{found:?}");
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

struct ClearNativeCatalog;

impl Drop for ClearNativeCatalog {
    fn drop(&mut self) {
        crate::deliver::force_native_catalog_unseen(false);
    }
}

#[test]
fn a_failed_delivery_before_the_pair_does_not_seal() {
    let _clear = ClearNativeCatalog;
    crate::deliver::force_native_catalog_unseen(true);
    let gap = crate::deliver::catalog("native-fixed").expect("delivery command");
    let line = crate::command_steps::render(&gap);
    assert!(line.contains("deliver-gap-v1"), "{line}");
    assert!(!line.contains('\n'), "{line}");
    let log = insert_before(&succession_log(true), "#(world/deliver-v1", &line);
    let found = reasons(&log);
    assert!(
        found.iter().any(|item| item == "second-pass-work"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_failed_succession_before_the_pair_does_not_seal() {
    let gap = crate::succeed::run("claim linux\n", "drift9a").expect("succession command");
    let line = crate::command_steps::render(&gap);
    assert!(line.contains("succession-gap-v1"), "{line}");
    assert!(!line.contains('\n'), "{line}");
    let log = succession_log(true);
    let marker = log
        .lines()
        .find(|item| item.starts_with("#(world/succession-v1"))
        .expect("succession");
    let log = log.replacen(marker, &format!("{line}\n{marker}"), 1);
    let found = reasons(&log);
    assert!(found.iter().any(|item| item == "support-1"), "{found:?}");
    assert!(found.iter().any(|item| item == "support-2"), "{found:?}");
    assert!(found.iter().any(|item| item == "support-10"), "{found:?}");
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_failed_checkout_before_the_pair_does_not_seal() {
    let gap = crate::land::run_args(&["checkout".to_owned(), "lc11-absent-checkout".to_owned()])
        .expect("checkout command");
    let line = crate::command_steps::render(&gap);
    assert!(line.contains("land-checkout-gap-v1"), "{line}");
    assert!(!line.contains('\n'), "{line}");
    let log = succession_log(true);
    let marker = log
        .lines()
        .find(|item| item.starts_with("#(world/land-checkout-v1"))
        .expect("checkout");
    let log = log.replacen(marker, &format!("{line}\n{marker}"), 1);
    let found = reasons(&log);
    assert!(found.iter().any(|item| item == "support-2"), "{found:?}");
    assert!(found.iter().any(|item| item == "support-3"), "{found:?}");
    assert!(found.iter().any(|item| item == "support-4"), "{found:?}");
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn an_empty_first_case_does_not_seal() {
    let log = succession_log(true)
        .replacen("(case \"preserve\")", "(case \"\")", 1)
        .replacen("(case \"stop\")", "(case \"\")", 1);
    let found = reasons(&log);
    assert!(
        found.iter().any(|item| item == "second-pass-work"),
        "{found:?}"
    );
    assert!(
        found.iter().any(|item| item == "repeated-action"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn an_unknown_first_case_does_not_seal() {
    let log = succession_log(true)
        .replacen("(case \"preserve\")", "(case \"invented\")", 1)
        .replacen("(case \"stop\")", "(case \"invented\")", 1);
    let found = reasons(&log);
    assert!(
        found.iter().any(|item| item == "second-pass-work"),
        "{found:?}"
    );
    assert!(
        found.iter().any(|item| item == "repeated-action"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn succession_change_ids_must_agree() {
    let other = "a".repeat(64);
    let from = format!("(change-id \"{CHANGE_ID}\")");
    let log = succession_log(true).replacen(&from, &format!("(change-id \"{other}\")"), 1);
    let found = reasons(&log);
    assert!(found.iter().any(|item| item == "support-2"), "{found:?}");
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_succession_second_pass_does_not_seal() {
    for (before, after) in [
        ("(converge-second 0)", "(converge-second 1)"),
        ("(deliver-second 0)", "(deliver-second 1)"),
        ("(holds 0)", "(holds 1)"),
        ("(recovery \"match\")", "(recovery \"held\")"),
    ] {
        let log = succession_log(true).replacen(before, after, 1);
        let found = reasons(&log);
        assert!(
            found.iter().any(|item| item == "second-pass-work"),
            "{before} -> {found:?}"
        );
        assert!(found.iter().all(|item| !item.starts_with("ok ")));
    }
}

#[test]
fn a_dot_version_is_not_a_world_version() {
    let log = succession_log(true).replacen("WORLD_VERSION 0.1.32", "WORLD_VERSION .", 1);
    let found = reasons(&log);
    assert!(found.iter().any(|item| item == "support-2"), "{found:?}");
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn one_succession_record_does_not_bind_the_release() {
    let log = succession_log(true);
    let line = log
        .lines()
        .find(|line| line.starts_with("#(world/succession-v1"))
        .expect("succession");
    let doubled = format!("{line}\n{line}\n");
    let log = log.replacen(&doubled, &format!("{line}\n"), 1);
    let found = reasons(&log);
    assert!(found.iter().any(|item| item == "support-10"), "{found:?}");
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_repeated_succession_count_does_not_seal() {
    for row in [0, 1] {
        for name in ["converge-second", "deliver-second", "holds"] {
            let mut inputs = native_inputs(&succession_log(true));
            contradict(&mut inputs.2.fresh, row, name);
            let found =
                match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
                    Ok(seal) => vec![format!("ok {:?}", seal.domain)],
                    Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect(),
                };
            assert!(
                found.iter().any(|item| item == "second-pass-work"),
                "row {row} {name} -> {found:?}"
            );
            assert!(found.iter().all(|item| !item.starts_with("ok ")));
        }
    }
}

fn contradict(bundle: &mut sim_kernel::Datum, row: usize, name: &str) {
    let sim_kernel::Datum::Node { fields, .. } = bundle else {
        panic!("bundle");
    };
    let Some((_, sim_kernel::Datum::Vector(rows))) = fields
        .iter_mut()
        .find(|(symbol, _)| symbol.as_qualified_str() == "succession")
    else {
        panic!("succession");
    };
    let sim_kernel::Datum::Node {
        fields: row_fields, ..
    } = &mut rows[row]
    else {
        panic!("row");
    };
    let donor = crate::deliver::parse_datum(&format!("#(world/marker ({name} 1))")).expect("donor");
    let sim_kernel::Datum::Node {
        fields: donor_fields,
        ..
    } = donor
    else {
        panic!("donor");
    };
    row_fields.push(donor_fields.into_iter().next().expect("field"));
}

fn specimen_member_is_a_gap(text: &str) {
    let mut inputs = native_inputs(&succession_log(true));
    let row = crate::deliver::parse_datum(text).expect("row");
    let sim_kernel::Datum::Node { fields, .. } = &mut inputs.2.fresh else {
        panic!("bundle");
    };
    let Some((_, sim_kernel::Datum::Vector(rows))) = fields
        .iter_mut()
        .find(|(symbol, _)| symbol.as_qualified_str() == "specimen")
    else {
        panic!("specimen");
    };
    rows.push(row);
    let found = match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => vec![format!("ok {:?}", seal.domain)],
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect::<Vec<_>>(),
    };
    assert!(
        found.iter().any(|item| item == "construction-specimen"),
        "{text} -> {found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

fn second_header_is_refused(log: &str) {
    let found = native_bundle_from_log(log).expect_err("second header");
    assert!(
        found.iter().any(|gap| gap.reason == "support-2"),
        "{found:?}"
    );
}

fn assert_not_native(log: &str) {
    let found = match native_bundle_from_log(log) {
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect::<Vec<_>>(),
        Ok(bundle) => {
            let mut inputs = native_inputs(&succession_log(true));
            inputs.2.fresh = bundle;
            match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
                Ok(seal) => vec![format!("ok {:?}", seal.domain)],
                Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect(),
            }
        }
    };
    assert!(
        found.iter().all(|item| !item.starts_with("ok ")),
        "{found:?}"
    );
}

#[test]
fn a_second_world_version_does_not_pool_records() {
    let qualified = succession_log(true);
    let trailed = format!(
        "{}\nWORLD_VERSION 0.1.32\n",
        qualified.replacen("WORLD_VERSION 0.1.32", "WORLD_VERSION .", 1)
    );
    second_header_is_refused(&trailed);
    second_header_is_refused(&format!("{qualified}\n{qualified}"));
    let body = qualified
        .lines()
        .filter(|line| !line.starts_with("#(world/succession-v1"))
        .collect::<Vec<_>>()
        .join("\n");
    let rows = qualified
        .lines()
        .filter(|line| line.starts_with("#(world/succession-v1"))
        .collect::<Vec<_>>()
        .join("\n");
    second_header_is_refused(&format!("{body}\nWORLD_VERSION 0.1.32\n{rows}\n"));
    let early = qualified
        .lines()
        .filter(|line| line.starts_with("#(world/land-checkout-v1"))
        .collect::<Vec<_>>()
        .join("\n");
    let later = qualified
        .lines()
        .filter(|line| !line.starts_with("#(world/land-checkout-v1"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_not_native(&format!("{early}\n{later}\n"));
    assert_not_native(&format!("WORLD_VERSION\n{qualified}"));
    assert_not_native(&format!("WORLD_VERSION.\n{qualified}"));
}

#[test]
fn a_repeated_specimen_reason_does_not_seal() {
    let mut inputs = native_inputs(&succession_log(true));
    let gap = crate::deliver::parse_datum(
        "#(world/fresh-gap-v1 (effects 0) (reason \"other\") (reason \"construction-specimen\") (resident true) (seal \"unclaimed\") (subprocesses 0))",
    )
    .expect("gap");
    let sim_kernel::Datum::Node { fields, .. } = &mut inputs.2.fresh else {
        panic!("bundle");
    };
    let Some((_, sim_kernel::Datum::Vector(rows))) = fields
        .iter_mut()
        .find(|(symbol, _)| symbol.as_qualified_str() == "specimen")
    else {
        panic!("specimen");
    };
    rows.push(gap);
    let found = match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => vec![format!("ok {:?}", seal.domain)],
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect::<Vec<_>>(),
    };
    assert!(
        found.iter().any(|item| item == "construction-specimen"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_missing_header_is_not_a_bundle() {
    for log in ["", "prose only\n"] {
        let found = native_bundle_from_log(log).expect_err("missing header");
        assert!(
            found.iter().any(|gap| gap.reason == "support-2"),
            "{log:?} -> {found:?}"
        );
    }
}

#[test]
fn a_non_vector_specimen_does_not_seal() {
    let mut inputs = native_inputs(&succession_log(true));
    let gap = crate::deliver::parse_datum(
        "#(world/fresh-gap-v1 (effects 0) (reason \"construction-specimen\") (resident true) (seal \"unclaimed\") (subprocesses 0))",
    )
    .expect("gap");
    let sim_kernel::Datum::Node { fields, .. } = &mut inputs.2.fresh else {
        panic!("bundle");
    };
    let Some((_, value)) = fields
        .iter_mut()
        .find(|(symbol, _)| symbol.as_qualified_str() == "specimen")
    else {
        panic!("specimen");
    };
    *value = gap;
    let found = match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => vec![format!("ok {:?}", seal.domain)],
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect::<Vec<_>>(),
    };
    assert!(
        found.iter().any(|item| item == "construction-specimen"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_shade_row_in_the_specimen_vector_does_not_seal() {
    for text in [
        "#(world/fresh-v1 (change \"shade-1\"))",
        "#(world/succession-v1 (change \"shade-1\"))",
        "#(world/fresh-v1 (change \"other\") (change \"shade-1\"))",
        "#(world/marker (change \"kept\"))",
    ] {
        specimen_member_is_a_gap(text);
    }
}

#[test]
fn an_omitted_specimen_field_does_not_seal() {
    let mut inputs = native_inputs(&succession_log(true));
    let sim_kernel::Datum::Node { fields, .. } = &mut inputs.2.fresh else {
        panic!("bundle");
    };
    let before = fields.len();
    fields.retain(|(symbol, _)| symbol.as_qualified_str() != "specimen");
    assert_eq!(fields.len(), before - 1);
    let found = match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => vec![format!("ok {:?}", seal.domain)],
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect::<Vec<_>>(),
    };
    assert!(
        found.iter().any(|item| item == "construction-specimen"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn a_second_specimen_field_does_not_seal() {
    let mut inputs = native_inputs(&succession_log(true));
    let gap = crate::deliver::parse_datum(
        "#(world/fresh-gap-v1 (effects 0) (reason \"construction-specimen\") (resident true) (seal \"unclaimed\") (subprocesses 0))",
    )
    .expect("gap");
    let sim_kernel::Datum::Node { fields, .. } = &mut inputs.2.fresh else {
        panic!("bundle");
    };
    fields.push((
        sim_kernel::Symbol::new("specimen"),
        sim_kernel::Datum::Vector(vec![gap]),
    ));
    let found = match derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4) {
        Ok(seal) => vec![format!("ok {:?}", seal.domain)],
        Err(gaps) => gaps.into_iter().map(|gap| gap.reason).collect::<Vec<_>>(),
    };
    assert!(
        found.iter().any(|item| item == "construction-specimen"),
        "{found:?}"
    );
    assert!(found.iter().all(|item| !item.starts_with("ok ")));
}

#[test]
fn linux_absent_is_not_portable_success_for_a_native_bundle() {
    let mut inputs = proved();
    inputs.2.fresh = native_bundle_from_log(&succession_log(false)).expect("bundle");
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("absent bundle is not portable");
    assert!(
        gaps.iter()
            .any(|gap| gap.reason == "fresh-record-unreadable")
    );
    assert!(gaps.iter().all(|gap| gap.reason != "linux-absent"));
}

#[test]
fn the_public_absent_specimen_is_refused_until_ten_supports_qualify() {
    let log = succession_log(false);
    assert!(
        log.starts_with("WORLD_VERSION ") && log.contains("#(world/"),
        "{log}"
    );
    assert!(log.contains("(linux \"absent\")") && log.contains("(realization \"model\")"));
    assert!(!log.contains("/home/") && !log.contains("bo-private"));
    let mut inputs = proved();
    inputs.2.fresh = native_bundle_from_log(&log).expect("public specimen");
    inputs.2.linux = LinuxBoundary::Native;
    let gaps = derive_completion(&inputs.0, &inputs.1, &inputs.2, &inputs.3, &inputs.4)
        .expect_err("absent model specimen is not a seal");
    let reasons: Vec<_> = gaps.iter().map(|gap| gap.reason.as_str()).collect();
    assert!(
        reasons.contains(&"linux-absent") && reasons.contains(&"model-seal"),
        "{reasons:?}"
    );
    let q = super::linux_stage_lines::qualified_inputs();
    let seal = derive_completion(&q.0, &q.1, &q.2, &q.3, &q.4).expect("ten supports");
    assert_eq!(seal.domain, SealDomain::LinuxNative);
    assert_eq!(seal.linux_supports(), Some([1, 2, 3, 4, 5, 6, 7, 8, 9, 10]));
    assert_ne!(seal.domain, SealDomain::PortableClosed);
}
