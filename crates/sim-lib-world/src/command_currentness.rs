// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use sim_kernel::{Export, Lib};

use super::{ModelDomainLoad, WorldCommandLib};
use crate::grant::refusal_reason;

#[test]
fn revoked_load_refuses_the_next_command_while_the_library_stays() {
    let command = WorldCommandLib::for_model_load(ModelDomainLoad {
        provider: "platform/site/model".to_owned(),
        loader: "loader/static-v1".to_owned(),
        artifact: "lib/world-command".to_owned(),
    })
    .expect("load");
    let projected = command
        .run(&[
            "sim".to_owned(),
            "project".to_owned(),
            "world/public-api-v1".to_owned(),
            "source/public-api".to_owned(),
            "pub fn project()".to_owned(),
        ])
        .expect("first project");
    let rendered = crate::command_steps::render(&projected);
    assert!(rendered.starts_with("#(world/projection-v1 "));
    assert!(rendered.contains("(shape \"world/config-v1\")"));

    let revoked = command
        .run(&["sim".to_owned(), "revoke".to_owned()])
        .expect_err("revoke");
    assert_eq!(refusal_reason(&revoked), "revoked");
    let refused = command
        .run(&[
            "sim".to_owned(),
            "project".to_owned(),
            "world/public-api-v1".to_owned(),
            "source/public-api".to_owned(),
            "pub fn after()".to_owned(),
        ])
        .expect_err("revoked project");
    assert_eq!(refusal_reason(&refused), "RevocationUnknownOrActive");
    assert!(command.manifest().exports.iter().any(|export| matches!(
        export,
        Export::Function { symbol, .. } if symbol.to_string() == "cli/main/world"
    )));
}
