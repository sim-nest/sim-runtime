// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One selected World journal on a verified native state directory.

use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use super::super::native_store;
use super::bind::{self, Attempt, Observation, Staged};

pub(crate) struct Operation<'a> {
    pub(super) root: PathBuf,
    dir: File,
    pub(super) kind: &'a str,
    pub(super) case: &'a str,
    pub(super) change: Option<&'a str>,
}

pub(crate) struct PreparedWrite {
    parent: Observation,
    stage: Option<Staged>,
    pub(crate) settlement: Option<native_store::Settlement>,
}

impl PreparedWrite {
    pub(crate) fn new(parent: Observation, stage: Option<Staged>) -> Self {
        Self {
            parent,
            stage,
            settlement: None,
        }
    }
}

impl<'a> Operation<'a> {
    pub(crate) fn open(
        root: &Path,
        kind: &'a str,
        case: &'a str,
        change: Option<&'a str>,
        create: bool,
    ) -> Option<Self> {
        if !super::operation_name(kind, case, change) {
            return None;
        }
        let dir = native_store::open_state(root, create)?;
        #[cfg(test)]
        if create && std::env::var_os("SIM_WORLD_NATIVE_WIDEN_AFTER_ENSURE").is_some() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o755));
        }

        Some(Self {
            root: root.into(),
            dir,
            kind,
            case,
            change,
        })
    }

    pub(crate) fn open_root(&self) -> Option<File> {
        let dir = native_store::open_state(&self.root, false)?;
        let opened = self.dir.metadata().ok()?;
        let named = dir.metadata().ok()?;
        (opened.dev() == named.dev() && opened.ino() == named.ino()).then_some(dir)
    }

    pub(super) fn directory(&self) -> PathBuf {
        super::operation_dir(&self.root, self.kind, self.case, self.change)
    }

    pub(crate) fn observe(&self) -> Observation {
        if self.open_root().is_none() {
            return Observation::Unreadable;
        }
        bind::observe_directory(&self.directory(), self.kind, self.case, self.change)
    }

    /// Persist the journal's state rename and the directory entries through
    /// which this call reached it. The journal synced its immutable objects
    /// and state file before the switch.
    pub(crate) fn sync_journal(&self) -> bool {
        let path = self.directory();
        for parent in path.ancestors() {
            #[cfg(test)]
            if parent == self.root
                && std::env::var_os("SIM_WORLD_NATIVE_DENY_REPLAY_ROOT_SYNC").is_some()
            {
                return false;
            }
            if !File::open(parent).is_ok_and(|dir| dir.sync_all().is_ok()) {
                return false;
            }
            if parent == self.root {
                return self.open_root().is_some();
            }
        }
        false
    }

    pub(crate) fn still_selects(&self, publication: &Observation) -> bool {
        #[cfg(test)]
        bind::drop_plain_journal(&self.root, self.kind, self.case);
        self.observe() == *publication
    }

    fn publication_check(&self) -> Observation {
        #[cfg(test)]
        if std::env::var_os("SIM_WORLD_NATIVE_FAIL_SECOND_JOURNAL").is_some() {
            return Observation::Unreadable;
        }
        self.observe()
    }

    pub(crate) fn publish(&self, write: &mut PreparedWrite) -> Option<Observation> {
        let parent = &write.parent;
        let stage = write.stage.as_ref().map(|saved| &saved.binding);
        let owned_parent = matches!(parent, Observation::Owned(..));
        #[cfg(test)]
        bind::drop_owned_journal(&self.directory());
        let seen = self.publication_check();
        #[cfg(test)]
        super::journal_claim::pause_first_observation();
        let outcome = if parent.lost_plain(&seen, stage) {
            Attempt::MissingHead
        } else if parent.same_parent(&seen) {
            bind::commit_payload(self, parent, stage, write.settlement.as_mut(), owned_parent)
        } else if matches!(seen, Observation::Owned(..)) {
            Attempt::ChangedParent
        } else {
            Attempt::Refused
        };
        match outcome {
            Attempt::Published(publication) => Some(publication),
            Attempt::MissingHead => {
                let absent = self.observe();
                if absent.no_head()
                    && let Attempt::Published(publication) = bind::commit_payload(
                        self,
                        &absent,
                        stage,
                        write.settlement.as_mut(),
                        owned_parent,
                    )
                {
                    Some(publication)
                } else {
                    None
                }
            }
            Attempt::ChangedParent => {
                if let Some(stage) = &write.stage {
                    stage.retire_unpublished(self);
                }
                None
            }
            Attempt::Refused => None,
        }
    }
}

/// A missing test binding admits only process-local delivery.
pub(crate) enum Delivery<'a> {
    Memory,
    Durable(Operation<'a>),
}

impl<'a> Delivery<'a> {
    pub(crate) fn select(change: Option<&'a str>, create: bool) -> Option<Self> {
        match super::bind() {
            super::Bind::Directory(root) => {
                Operation::open(&root, "deliver", "native", change, create).map(Self::Durable)
            }
            super::Bind::Memory => Some(Self::Memory),
            super::Bind::Unavailable => None,
        }
    }
}
