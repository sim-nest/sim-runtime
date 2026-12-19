// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Private disk scratch for proof processes and their compiler.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub(crate) fn directory(prefix: &str) -> io::Result<tempfile::TempDir> {
    let root = match std::env::var_os("TMPDIR").filter(|p| !p.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => {
            let cache = std::env::var_os("XDG_CACHE_HOME")
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".cache")))
                .ok_or_else(|| io::Error::other("no proof scratch directory"))?;
            std::fs::create_dir_all(&cache)?;
            cache
        }
    };
    create_in(&root, prefix)
}

fn create_in(root: &Path, prefix: &str) -> io::Result<tempfile::TempDir> {
    let root = root.canonicalize()?;
    let mount = rustix::fs::statfs(&root)?;
    // Linux RAMFS_MAGIC and TMPFS_MAGIC, as defined in linux/magic.h.
    if matches!(mount.f_type as u32, 0x8584_58f6 | 0x0102_1994)
        || ["/tmp", "/run", "/dev/shm"]
            .iter()
            .any(|p| root.starts_with(p))
    {
        return Err(io::Error::other("proof scratch requires a disk directory"));
    }
    tempfile::Builder::new()
        .prefix(prefix)
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in(root)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    #[test]
    fn proof_scratch_is_private_and_retired_with_the_operation() {
        let dir = super::directory("sim-proof-scratch-test-").unwrap();
        let path = dir.path().to_owned();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        drop(dir);
        assert!(!path.exists());
        assert!(super::create_in(Path::new("/tmp"), "sim-proof-").is_err());
    }
}
