// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Admitted disclosure inputs are checked again immediately before a
//! destination update. A grant, review, head, archive, validation, audit,
//! or binding that no longer matches that admission does not update.

use std::path::Path;

use super::Binding;

pub(super) fn still_admitted(root: &Path, admitted: &Binding) -> Result<(), &'static str> {
    let observed = super::load_observed(root)?;
    super::compare(admitted, &observed)?;
    super::require_evidence(admitted, &observed)?;
    let current = super::load_binding(root)?;
    same_admission(admitted, &current)?;
    let repo = super::repo_dir(root)?;
    super::git_scan::match_git(&repo, admitted)?;
    super::git_scan::history_clear(&repo, admitted)?;
    super::git_scan::package_clear(&observed.package, admitted)?;
    Ok(())
}

/// Compares the original admission again after the held history scan.
///
/// This read does not accept a replacement grant, review, head, archive,
/// validation, audit, or binding as a new operation.
pub(super) fn reread_admission(root: &Path, admitted: &Binding) -> Result<(), &'static str> {
    let observed = super::load_observed(root)?;
    super::compare(admitted, &observed)?;
    super::require_evidence(admitted, &observed)?;
    let current = super::load_binding(root)?;
    same_admission(admitted, &current)?;
    let repo = super::repo_dir(root)?;
    super::git_scan::match_git(&repo, admitted)?;
    super::git_scan::package_clear(&observed.package, admitted)?;
    Ok(())
}

fn same_admission(admitted: &Binding, current: &Binding) -> Result<(), &'static str> {
    if current.destination != admitted.destination {
        return Err("changed-destination");
    }
    if current.base != admitted.base {
        return Err("changed-base");
    }
    if current.candidate != admitted.candidate {
        return Err("changed-head");
    }
    if current.bytes != admitted.bytes {
        return Err("changed-archive");
    }
    if current.grant != admitted.grant {
        return Err("changed-grant");
    }
    if current.validation != admitted.validation {
        return Err("unchecked-validation");
    }
    if current.review != admitted.review {
        return Err("stale-review");
    }
    if current.audit != admitted.audit {
        return Err("unchecked-audit");
    }
    if current.remote != admitted.remote || current.expect != admitted.expect {
        return Err("changed-destination");
    }
    if current.tokens != admitted.tokens
        || current.digests != admitted.digests
        || current.blobs != admitted.blobs
    {
        return Err("unchecked-disclosure");
    }
    Ok(())
}
