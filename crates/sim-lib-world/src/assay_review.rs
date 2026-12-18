// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reopen the frozen assay for the projection implementation linked into World.

use sim_incremental_core::projection::{FactId, FederatedClosure, PackageIdentity};

use super::{
    WorldConfigShape, WorldError, canonical, hex, seal_subject, semantic_provider, subject_datum,
    universe,
};

// This 0.1.37 freeze covers the proof worker sources, graphs, fact values,
// deltas, policy, shape and workspace provider. The provider hashes are kernel
// string content IDs of the four files measured by the projection installer.
// Registry 0.5.3 is archive 1b8007d9fc7c727277877f7d0f57a171af091367798e7809af2e0b5c347336fa.
const FROZEN_SUBJECT: &str = "20f2bbc2560a9903d73560d4e8cd64095dd3447abffd10e91101edfb9b1f5fda";
const WORKSPACE_PROVIDER: [u8; 32] = [
    0x4b, 0x9f, 0x7e, 0xa4, 0x8b, 0x50, 0x91, 0x4c, 0x63, 0x79, 0x64, 0x5b, 0x7c, 0xca, 0x87, 0x5e,
    0x22, 0x5a, 0xd3, 0x0c, 0x3a, 0x6e, 0xd4, 0x64, 0x9e, 0x51, 0x05, 0xcf, 0x02, 0x5a, 0x28, 0x9d,
];
const REGISTRY_PROVIDER: [u8; 32] = [
    0xa4, 0xdf, 0xe5, 0x16, 0x38, 0xbe, 0x52, 0x82, 0x54, 0x53, 0x9c, 0x1c, 0x90, 0xc0, 0xbb, 0x3d,
    0x9c, 0x45, 0x7a, 0x2e, 0xca, 0x92, 0x52, 0x92, 0x37, 0xdc, 0x7b, 0x93, 0xdb, 0xc8, 0x54, 0x15,
];

pub(crate) fn reviewed_subject() -> Result<String, WorldError> {
    let (_, package, shape) = semantic_provider()?;
    check(&universe()?, &seal_subject(None)?, &package, &shape)
}

fn check(
    facts: &[FactId],
    closure: &FederatedClosure,
    package: &PackageIdentity,
    shape: &WorldConfigShape,
) -> Result<String, WorldError> {
    if !matches!(package.code.bytes, WORKSPACE_PROVIDER | REGISTRY_PROVIDER) {
        return Err(WorldError::Qualification(
            "unreviewed assay provider".to_owned(),
        ));
    }
    let digest = |identity| -> Result<String, WorldError> {
        let subject = subject_datum(facts, closure, identity, shape)?;
        Ok(hex(&subject.content_id().map_err(canonical)?.bytes))
    };
    let mut reference = package.clone();
    reference.version = "0.1.37".to_owned();
    reference.code.bytes = WORKSPACE_PROVIDER;
    let frozen = digest(&reference)?;
    if frozen != FROZEN_SUBJECT {
        return Err(WorldError::Qualification(
            "changed assay baseline".to_owned(),
        ));
    }
    // Only the compiled World version and admitted provider code can differ
    // from the original freeze. A retained stage still has to match this image.
    if *package == reference {
        Ok(frozen)
    } else {
        digest(package)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assay::GraphMutation;

    #[test]
    fn both_provider_sources_reconstruct_their_frozen_subjects() {
        let (_, mut package, shape) = semantic_provider().unwrap();
        let facts = universe().unwrap();
        let closure = seal_subject(None).unwrap();
        package.version = "0.1.37".to_owned();
        for (code, expected) in [
            (WORKSPACE_PROVIDER, FROZEN_SUBJECT),
            (
                REGISTRY_PROVIDER,
                "6282bfa35a1da05b509f82092301fe9498928f376907ef99d0aa6acf61a94379",
            ),
        ] {
            package.code.bytes = code;
            assert_eq!(check(&facts, &closure, &package, &shape).unwrap(), expected);
        }
        package.version = "0.1.38".to_owned();
        let current = check(&facts, &closure, &package, &shape).unwrap();
        let bytes = subject_datum(&facts, &closure, &package, &shape).unwrap();
        assert_eq!(current, hex(&bytes.content_id().unwrap().bytes));
        package.version = "0.1.37".to_owned();
        assert_ne!(current, check(&facts, &closure, &package, &shape).unwrap());
    }

    #[test]
    fn a_changed_graph_or_unknown_provider_cannot_supply_a_law() {
        let (_, mut package, shape) = semantic_provider().unwrap();
        let facts = universe().unwrap();
        let changed = seal_subject(Some(GraphMutation::Edge(1, 0))).unwrap();
        assert!(check(&facts, &changed, &package, &shape).is_err());
        package.code.bytes[0] ^= 1;
        assert!(check(&facts, &seal_subject(None).unwrap(), &package, &shape).is_err());
    }
}
