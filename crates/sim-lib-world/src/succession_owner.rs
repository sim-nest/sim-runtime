// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Succession owner record and the stage-one occurrence it binds.
//!
//! The owner renders the record this command produced, keeps those bytes,
//! and bonds stage one to their digest. A host line appended after the
//! guest exits is not part of the record. A caller-chosen occurrence is
//! not this digest.

use sha2::{Digest, Sha256};
use sim_kernel::{Datum, Symbol};

use crate::WorldError;

pub(crate) fn begin_retention() -> Result<Datum, WorldError> {
    if !crate::stage_one::begin_succession() {
        return Err(WorldError::Qualification("succession-record".to_owned()));
    }
    Ok(Datum::Node {
        tag: Symbol::qualified("world", "succession-open-v1"),
        fields: Vec::new(),
    })
}

pub(crate) fn retain_and_bind(export: &str, change: &str) -> Result<Datum, WorldError> {
    let record = super::run(export, change)?;
    // A nested succeed is a proof specimen. Its datum is the specimen.
    // The owner's published bytes stay the record stage one already bound.
    if crate::stage_one::publication_is_nested() {
        return Ok(record);
    }
    let Some(text) = crate::stage_one::publish_succession(&record) else {
        return Err(WorldError::Qualification("succession-record".to_owned()));
    };
    retain_compiled_use(change, &text);
    let bound = crate::stage_one::read_succession().unwrap_or(text);
    crate::stage_one::execute_for(&occurrence_of(&bound))?;
    Ok(record)
}

/// Run installed production when the open log has no protected-use row.
///
/// The observation is the row production appends. A refusal or a fault
/// leaves the row absent, so claim 5 stays unproved. A row already in the
/// log is the caller's record and is not replaced.
fn retain_compiled_use(change: &str, published: &str) {
    if !crate::stage_one::succession_is_open() {
        return;
    }
    if published
        .lines()
        .any(|line| line.starts_with("#(world/protected-use-v1"))
    {
        return;
    }
    let Ok(product) = crate::product::WorldProduct::bundled() else {
        return;
    };
    let _ = crate::product::protected::command(&product, change, "");
}

pub(crate) fn occurrence_of(text: &str) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(text.as_bytes()) {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// Return the subject only when every native succession names this very input.
pub(crate) fn selected_subject(log: &str, input: &str) -> Option<(String, String)> {
    use crate::evidence::release_claim::closure_claim::{node_fields, string_field};
    let change = super::parse_change(input).ok()?;
    let bundle = crate::completion::native_bundle_from_log(log).ok()?;
    let fields = node_fields(&bundle, "world/linux-native-v1")?;
    let (_, Datum::Vector(rows)) = fields
        .iter()
        .find(|(key, _)| key.as_qualified_str() == "succession")?
    else {
        return None;
    };
    if rows.is_empty() {
        return None;
    }
    for row in rows {
        let fields = node_fields(row, "world/succession-v1")?;
        if string_field(fields, "selection")? != input
            || string_field(fields, "project")? != change.project
            || string_field(fields, "change")? != change.id
            || string_field(fields, "origin")? != "registry"
            || string_field(fields, "closed")? != "linux"
        {
            return None;
        }
    }
    Some((change.project, change.id))
}

#[cfg(test)]
mod tests {
    use sim_kernel::{Datum, Symbol};

    struct ClearRoot;

    impl Drop for ClearRoot {
        fn drop(&mut self) {
            crate::stage_one::set_stage_observation_root(None);
        }
    }

    #[test]
    fn a_nested_succeed_keeps_the_owner_record() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(root.clone()));
        let record = Datum::Node {
            tag: Symbol::qualified("world", "succession-v1"),
            fields: vec![(Symbol::new("change"), Datum::String("shade-1".to_owned()))],
        };
        let owned = crate::stage_one::publish_succession(&record).expect("owner record");
        let export = "\
export world/succession-export-v1
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project lantern
input provider/widget observed widget-body
input remote/hostile unavailable -
branch private
";
        let change = "shade-1 lantern provider/shade observed shade-next";
        let _hold = crate::stage_one::PublicationHold::enter();
        super::retain_and_bind(export, change).expect("nested succeed");
        assert_eq!(
            crate::stage_one::read_succession().expect("retained"),
            owned
        );
        drop(_hold);
        assert!(!crate::stage_one::publication_is_nested());
        let _ = std::fs::remove_dir_all(root);
    }
}
