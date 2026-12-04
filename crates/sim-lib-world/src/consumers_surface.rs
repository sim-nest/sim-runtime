// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Loaded boot, published index route, packaged recipe, and brochure.

use super::*;

const READ_ONLY_LINE: &str =
    "#(world/read-only-v1 (effects 0) (capabilities []) (requires []) (resident true))";
const RECEIPT: &str = "#(world/load-receipt-v1 (provider \"platform/site/model\") (loader \"loader/static-v1\") (artifact \"lib/world-command\"))";
const RECIPE_EXPECTED: &str = "(world/project world/diff world/why)";

#[test]
fn the_loaded_boot_keeps_the_index_route_recipe_and_brochure() {
    let loaded = execute().expect("loaded consumers");
    assert!(loaded.project.contains(SHAPE), "{}", loaded.project);
    assert!(loaded.project.contains(RECEIPT), "{}", loaded.project);
    assert!(
        loaded.same_diff.contains("(changed false)"),
        "{}",
        loaded.same_diff
    );
    assert!(loaded.why.contains(CONCLUSION), "{}", loaded.why);
    assert!(loaded.index.contains(EXPLAIN_ROUTE), "{}", loaded.index);
    assert!(loaded.index.contains(COMMAND_ROUTE), "{}", loaded.index);
    assert!(loaded.index.contains(WORLD_RECIPE), "{}", loaded.index);
    let (record, receipt) = two_lines(&loaded.read_only);
    assert_eq!(record, READ_ONLY_LINE);
    assert_eq!(receipt, RECEIPT);

    let brochure = include_str!("../BROCHURE.md");
    for heading in [
        "# sim-lib-world\n",
        "In one line:",
        "## What it gives you",
        "## Why you will be glad",
        "## Where it fits",
    ] {
        assert!(brochure.contains(heading), "{heading}");
    }
    assert!(brochure.contains(
        "Trusted native code and closed Wasm have explicit, separate admission contracts."
    ));

    let recipe = include_str!("../recipes/01-projection/world-explain/recipe.toml");
    assert!(recipe.contains("id = \"world-explain\""));
    let expected = include_str!("../recipes/01-projection/world-explain/expected.txt");
    assert_eq!(expected.trim(), RECIPE_EXPECTED);
    let purpose = include_str!("../recipes/01-projection/world-explain/purpose.md");
    assert!(purpose.contains("owns no observation or effect capability"));
}

fn two_lines(text: &str) -> (&str, &str) {
    let mut lines = text.lines();
    let first = lines.next().expect("first line");
    let second = lines.next().expect("second line");
    assert!(lines.next().is_none(), "{text}");
    (first, second)
}
