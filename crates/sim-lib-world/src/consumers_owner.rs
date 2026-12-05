// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Replaced and dead owners, and wrong installation identities.

use sim_incremental_core::projection::ConfigShapeVerifier;
use sim_kernel::{Datum, Symbol};

use super::{FACT, INPUT, KIND, SHAPE, entry_exported, handoff, load_once, open_session};
use crate::WorldError;
use crate::command::{ModelDomainLoad, WorldCommandLib};
use crate::grant::refusal_reason;
use crate::provider::{self, WorldConfigShape};

const RECEIPT: &str = "#(world/load-receipt-v1 (provider \"platform/site/model\") (loader \"loader/static-v1\") (artifact \"lib/world-command\"))";
const PURPOSE: &str = "#(world/canary-gap-v1 (destination \"git/branch/canary-3\") (dispatches 0) (effects 0) (purpose \"world/deliver\") (realization \"model\") (reason \"wrong-purpose\") (resident true) (source \"git/branch/main\") (subprocesses 0))";

fn two_lines(text: &str) -> (&str, &str) {
    let mut lines = text.lines();
    let first = lines.next().expect("first line");
    let second = lines.next().expect("second line");
    assert!(lines.next().is_none(), "{text}");
    (first, second)
}

fn require_project(text: &str) {
    let (first, second) = two_lines(text);
    assert!(first.starts_with("#(world/projection-v1 "), "{first}");
    assert!(first.contains(SHAPE), "{first}");
    assert_eq!(second, RECEIPT);
}

#[test]
fn the_loaded_admission_refuses_a_replaced_generation_and_a_dead_owner() {
    let mut session = open_session();
    load_once(&mut session, &["world", "project", KIND, FACT, INPUT]).expect("load");
    let projected =
        handoff(&mut session, &["world", "project", KIND, FACT, INPUT]).expect("project");
    assert!(projected.ok, "{}", projected.detail);
    require_project(&projected.text);

    let purpose = handoff(
        &mut session,
        &[
            "world",
            "canary",
            "model",
            "git/branch/main",
            "git/branch/canary-3",
            "world/deliver",
        ],
    )
    .expect("purpose");
    assert!(purpose.ok, "{}", purpose.detail);
    let (gap, receipt) = two_lines(&purpose.text);
    assert_eq!(gap, PURPOSE);
    assert_eq!(receipt, RECEIPT);
    assert!(!purpose.text.contains("world/projection-v1"));
    assert!(!purpose.text.contains("model-commit"));

    let replaced = handoff(&mut session, &["world", "replace"]).expect("replace");
    assert!(!replaced.ok);
    assert_eq!(
        replaced.text,
        "#(world/refusal-v1 (call \"replace\") (reason \"replaced\"))"
    );
    assert!(
        replaced
            .detail
            .contains("evaluation error: world refused replace: replaced"),
        "{}",
        replaced.detail
    );
    let stale_generation =
        handoff(&mut session, &["world", "project", KIND, FACT, INPUT]).expect("replaced project");
    assert!(!stale_generation.ok);
    assert!(
        stale_generation.text.is_empty(),
        "{}",
        stale_generation.text
    );
    assert!(
        stale_generation
            .detail
            .contains("evaluation error: foreign checker-owner generation"),
        "{}",
        stale_generation.detail
    );
    assert!(stale_generation.detail.contains("cli/main/world"));

    let reopened = handoff(&mut session, &["world", "reopen"]).expect("reopen");
    assert!(reopened.ok, "{}", reopened.detail);
    let (custody, receipt) = two_lines(&reopened.text);
    assert_eq!(
        custody,
        "#(world/custody-v1 (call \"reopen\") (disposition \"done\"))"
    );
    assert_eq!(receipt, RECEIPT);
    let again = handoff(&mut session, &["world", "project", KIND, FACT, INPUT])
        .expect("project after reopen");
    assert!(again.ok, "{}", again.detail);
    require_project(&again.text);

    let dropped = handoff(&mut session, &["world", "drop-owner"]).expect("drop");
    assert!(!dropped.ok);
    assert_eq!(
        dropped.text,
        "#(world/refusal-v1 (call \"drop-owner\") (reason \"checker owner is not live\"))"
    );
    let dead =
        handoff(&mut session, &["world", "project", KIND, FACT, INPUT]).expect("dead project");
    assert!(!dead.ok);
    assert!(dead.text.is_empty(), "{}", dead.text);
    assert!(
        dead.detail
            .contains("evaluation error: checker owner is not live"),
        "{}",
        dead.detail
    );
    assert!(!dead.text.contains("world/projection-v1"));
    assert!(entry_exported(&session));
}

#[test]
fn a_qualified_load_refuses_the_wrong_artifact_provider_and_loader() {
    assert_eq!(
        refusal_reason(&refuse(ModelDomainLoad {
            provider: "platform/site/model".to_owned(),
            loader: "loader/static-v1".to_owned(),
            artifact: "lib/other".to_owned(),
        })),
        "wrong artifact"
    );
    assert_eq!(
        refusal_reason(&refuse(ModelDomainLoad {
            provider: "platform/site/other".to_owned(),
            loader: "loader/static-v1".to_owned(),
            artifact: "lib/world-command".to_owned(),
        })),
        "wrong provider"
    );
    assert_eq!(
        refusal_reason(&refuse(ModelDomainLoad {
            provider: "platform/site/model".to_owned(),
            loader: "loader/other".to_owned(),
            artifact: "lib/world-command".to_owned(),
        })),
        "wrong loader"
    );
}

fn refuse(load: ModelDomainLoad) -> WorldError {
    match WorldCommandLib::for_model_load(load) {
        Ok(_) => panic!("qualified load admitted a different installation"),
        Err(error) => error,
    }
}

#[test]
fn the_world_config_shape_refuses_a_foreign_shape_and_a_wrong_tag() {
    let id =
        provider::content_id(Datum::String("shape/world-config-v1".to_owned())).expect("shape id");
    let shape = WorldConfigShape { id: id.clone() };
    shape
        .verify(&id, &provider::config())
        .expect("qualified shape");
    let foreign = provider::content_id(Datum::String("shape/other".to_owned())).expect("foreign");
    assert_eq!(
        shape
            .verify(&foreign, &provider::config())
            .expect_err("foreign"),
        "unknown world projection config Shape"
    );
    let wrong_tag = Datum::Node {
        tag: Symbol::qualified("world", "config-v2"),
        fields: Vec::new(),
    };
    assert_eq!(
        shape.verify(&id, &wrong_tag).expect_err("tag"),
        "world projection config has the wrong Shape tag"
    );
}
