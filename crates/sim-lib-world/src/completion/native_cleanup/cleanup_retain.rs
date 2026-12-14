// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Retained flock intervals for one native cleanup occurrence.
//!
//! `observe_hold` writes this record after a trace that stayed strictly
//! under five seconds. A later `prove complete` reads it by the evidence
//! occurrence. A missing file, a short trace, a gap at the ceiling, or a
//! different occurrence is not a cleanup witness.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::WorldError;

const HEADER: &str = "native-cleanup-hold-v1";
const DIR_NAME: &str = "cleanup-hold";
const LIMIT_BYTES: u64 = 4096;

pub(super) fn retain(root: &Path, occurrence: &str, intervals: &[u128]) -> Result<(), WorldError> {
    if !acceptable(occurrence, intervals) {
        return Err(fault());
    }
    let dir = hold_dir(root).ok_or_else(fault)?;
    let body = encode(occurrence, intervals);
    let temporary = dir.join(format!(".{occurrence}.tmp"));
    let final_path = dir.join(occurrence);
    write_private(&temporary, body.as_bytes())?;
    fs::rename(&temporary, &final_path).map_err(|_| fault())?;
    let _ = fs::remove_file(&temporary);
    Ok(())
}

pub(super) fn read_verified(root: &Path, occurrence: &str) -> Option<Vec<u128>> {
    if !safe_component(occurrence) {
        return None;
    }
    let path = root.join(DIR_NAME).join(occurrence);
    let text = read_private(&path)?;
    decode(occurrence, &text).filter(|intervals| acceptable(occurrence, intervals))
}

fn acceptable(occurrence: &str, intervals: &[u128]) -> bool {
    let ceiling = super::NativeCleanup::silence_ceiling_ns();
    safe_component(occurrence) && intervals.len() >= 3 && intervals.iter().all(|gap| *gap < ceiling)
}

fn safe_component(occurrence: &str) -> bool {
    let bytes = occurrence.as_bytes();
    (1..=128).contains(&bytes.len())
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && occurrence != "."
        && occurrence != ".."
}

fn encode(occurrence: &str, intervals: &[u128]) -> String {
    let mut body = format!("{HEADER}\n{occurrence}\n{}\n", intervals.len());
    for gap in intervals {
        body.push_str(&gap.to_string());
        body.push('\n');
    }
    body
}

fn decode(occurrence: &str, text: &str) -> Option<Vec<u128>> {
    if !text.ends_with('\n') || text.bytes().any(|byte| byte == b'\r') {
        return None;
    }
    let mut lines = text.lines();
    if lines.next()? != HEADER || lines.next()? != occurrence {
        return None;
    }
    let count: usize = lines.next()?.parse().ok()?;
    let mut intervals = Vec::with_capacity(count);
    for _ in 0..count {
        let gap = lines.next()?.parse().ok()?;
        intervals.push(gap);
    }
    if lines.next().is_some() || intervals.len() != count {
        return None;
    }
    Some(intervals)
}

fn hold_dir(root: &Path) -> Option<PathBuf> {
    let dir = root.join(DIR_NAME);
    match fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() && meta.permissions().mode() & 0o077 == 0 => Some(dir),
        Ok(_) => None,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let mut builder = DirBuilder::new();
            builder.mode(0o700);
            builder.create(&dir).ok()?;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).ok()?;
            let created = fs::symlink_metadata(&dir).ok()?;
            if created.is_dir() && created.permissions().mode() & 0o077 == 0 {
                Some(dir)
            } else {
                None
            }
        }
        Err(_) => None,
    }
}

fn write_private(path: &Path, body: &[u8]) -> Result<(), WorldError> {
    if body.len() > usize::try_from(LIMIT_BYTES).unwrap_or(usize::MAX) {
        return Err(fault());
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(|_| fault())?;
    file.write_all(body).map_err(|_| fault())?;
    file.sync_all().map_err(|_| fault())?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|_| fault())?;
    Ok(())
}

fn read_private(path: &Path) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 || meta.len() > LIMIT_BYTES {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut body = String::new();
    file.take(LIMIT_BYTES.saturating_add(1))
        .read_to_string(&mut body)
        .ok()?;
    if u64::try_from(body.len()).unwrap_or(u64::MAX) > LIMIT_BYTES {
        return None;
    }
    Some(body)
}

fn fault() -> WorldError {
    WorldError::Qualification("cleanup-retain".to_owned())
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    use super::super::observe_for;

    struct ClearRoot;

    impl Drop for ClearRoot {
        fn drop(&mut self) {
            crate::stage_one::set_stage_observation_root(None);
        }
    }

    #[test]
    fn prove_complete_reopens_the_retained_flock_by_occurrence() {
        let stage = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(stage.clone()));
        let log = open_log("retain-once");
        let occurrence = crate::succeed::occurrence_of(&log);
        crate::stage_one::execute_for(&occurrence).expect("stage owner");
        let document = document(&log);
        let ceiling = super::super::NativeCleanup::silence_ceiling_ns();
        super::super::with_native_dir(|| {
            let absent = run(&document);
            assert!(support_9(&absent), "{}", field(&absent, "missing"));
            plant(&occurrence, &super::encode(&occurrence, &[1, 2]));
            let short = run(&document);
            assert!(support_9(&short), "{}", field(&short, "missing"));
            plant(&occurrence, &super::encode(&occurrence, &[1, 2, ceiling]));
            let silent = run(&document);
            assert!(support_9(&silent), "{}", field(&silent, "missing"));
            plant(&occurrence, &super::encode("other-occurrence", &[1, 2, 3]));
            let mismatched = run(&document);
            assert!(support_9(&mismatched), "{}", field(&mismatched, "missing"));
            observe_for(&occurrence).expect("selected flock");
            let matched = run(&document);
            assert!(
                !support_9(&matched),
                "retained flock stayed open: {}",
                field(&matched, "missing")
            );
            assert!(
                !field(&matched, "missing").is_empty(),
                "matched flock sealed the open log"
            );
            for returned in [&absent, &short, &silent, &mismatched, &matched] {
                let missing = field(returned, "missing");
                assert_eq!(field(returned, "domain"), "", "{missing}");
                assert!(
                    missing.lines().all(|line| line != "claim 21 support-10"),
                    "{missing}"
                );
                assert!(
                    missing
                        .lines()
                        .all(|line| line != "claim 8 support-missing"),
                    "{missing}"
                );
            }
        });
        let _ = std::fs::remove_dir_all(stage);
    }

    fn plant(occurrence: &str, body: &str) {
        let root = super::super::native_root().expect("native dir");
        let dir = super::hold_dir(&root).expect("cleanup owner");
        super::write_private(&dir.join(occurrence), body.as_bytes()).expect("plant");
    }

    fn open_log(marker: &str) -> String {
        assert!(crate::stage_one::begin_succession());
        let export = "\
export world/succession-export-v1
linux native
package sim-incremental-core 0.5.2 registry
package sim-storage-port 0.2.2 registry
package sim-lib-world 0.1.1 registry
project bramble
input provider/widget observed widget-body
input remote/hostile unavailable -
";
        let change = format!("{marker} bramble provider/marker observed marker-next");
        for _ in 0..2 {
            let record = crate::succeed::run(export, &change).expect("succession");
            crate::stage_one::publish_succession(&record).expect("publish");
        }
        crate::fresh::run(export, &change).expect("first fresh");
        crate::fresh::run(export, &change).expect("second fresh");
        crate::stage_one::read_succession().expect("retained")
    }

    fn document(log: &str) -> String {
        let mut text = String::from("sim-world-completion-evidence-v1\nsuccession\n");
        text.push_str(log);
        text.push_str(".\nedge 4 5\nedge 1 2\n");
        text
    }

    fn run(document: &str) -> Datum {
        crate::ProveCommandLib::new()
            .run(&[
                "prove".to_owned(),
                "complete".to_owned(),
                document.to_owned(),
            ])
            .expect("complete")
    }

    fn support_9(value: &Datum) -> bool {
        field(value, "missing")
            .lines()
            .any(|line| line == "claim 20 support-9")
    }

    fn field(value: &Datum, name: &str) -> String {
        let Datum::Node { tag, fields } = value else {
            panic!("not a node");
        };
        assert_eq!(tag.as_qualified_str(), "world/completion-return-v1");
        for (field, inner) in fields {
            if field.to_string() == name {
                let Datum::String(text) = inner else {
                    panic!("{name} is not text");
                };
                return text.clone();
            }
        }
        panic!("missing {name}");
    }
}
