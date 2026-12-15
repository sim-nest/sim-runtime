// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Retained flock intervals for one native cleanup occurrence.
//!
//! `observe_hold` writes this record after a trace that stayed strictly
//! under five seconds, including the bond that hold issued. A later hold
//! for the same occurrence leaves that trace and its producer commitment
//! in place. A later `prove complete` restores that bond by the evidence
//! occurrence. A missing file, a short trace, a gap at the ceiling, a
//! different occurrence, a bond line that does not match, a changed
//! interval under that same bond, or a count whose bytes are not the
//! canonical decimal is not a cleanup witness.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::WorldError;

const HEADER: &str = "native-cleanup-hold-v1";
const DIR_NAME: &str = "cleanup-hold";
const LIMIT_BYTES: u64 = 4096;

pub(super) struct RecordedHold {
    pub(super) intervals: Vec<u128>,
    pub(super) bond_n: u64,
    pub(super) bond_mac: [u8; 32],
}

pub(super) fn retain(
    root: &Path,
    occurrence: &str,
    intervals: &[u128],
    bond_n: u64,
    bond_mac: &[u8; 32],
) -> Result<(), WorldError> {
    if !acceptable(occurrence, intervals) || bond_n == 0 || *bond_mac == [0; 32] {
        return Err(fault());
    }
    let body = encode(occurrence, intervals, bond_n, bond_mac);
    match crate::stage_one::record_cleanup(root, occurrence, bond_mac, || {
        hold_dir(root).is_some_and(|dir| publish_trace(&dir, occurrence, body.as_bytes()).is_ok())
    }) {
        crate::stage_one::CleanupCommit::Stored => Ok(()),
        crate::stage_one::CleanupCommit::Kept => Err(kept()),
        crate::stage_one::CleanupCommit::Refused => Err(fault()),
    }
}

pub(super) fn read_verified(root: &Path, occurrence: &str) -> Option<RecordedHold> {
    if !safe_component(occurrence) {
        return None;
    }
    let path = root.join(DIR_NAME).join(occurrence);
    let text = read_private(&path)?;
    let recorded = decode(occurrence, &text)?;
    (acceptable(occurrence, &recorded.intervals)
        && crate::stage_one::cleanup_matches(root, occurrence, &recorded.bond_mac))
    .then_some(recorded)
}

fn acceptable(occurrence: &str, intervals: &[u128]) -> bool {
    safe_component(occurrence) && super::healthy_intervals(intervals)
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

fn encode(occurrence: &str, intervals: &[u128], bond_n: u64, bond_mac: &[u8; 32]) -> String {
    let mut body = format!("{HEADER}\n{occurrence}\n{}\n", intervals.len());
    for gap in intervals {
        body.push_str(&gap.to_string());
        body.push('\n');
    }
    body.push_str("bond ");
    body.push_str(&bond_n.to_string());
    body.push(' ');
    body.push_str(&encode_mac(bond_mac));
    body.push('\n');
    body
}

fn decode(occurrence: &str, text: &str) -> Option<RecordedHold> {
    if !text.ends_with('\n') || text.bytes().any(|byte| byte == b'\r') {
        return None;
    }
    let mut lines = text.lines();
    if lines.next()? != HEADER || lines.next()? != occurrence {
        return None;
    }
    let count: usize = canonical_number(lines.next()?)?;
    if count > text.len() / 2 {
        return None;
    }
    let mut intervals = Vec::with_capacity(count);
    for _ in 0..count {
        let gap: u128 = canonical_number(lines.next()?)?;
        intervals.push(gap);
    }
    let bond = lines.next()?;
    if lines.next().is_some() || intervals.len() != count {
        return None;
    }
    let mut parts = bond.split(' ');
    if parts.next()? != "bond" {
        return None;
    }
    let bond_n: u64 = canonical_number(parts.next()?)?;
    let bond_mac = decode_mac(parts.next()?)?;
    if parts.next().is_some() || bond_n == 0 || bond_mac == [0; 32] {
        return None;
    }
    Some(RecordedHold {
        intervals,
        bond_n,
        bond_mac,
    })
}

fn canonical_number<T>(text: &str) -> Option<T>
where
    T: std::str::FromStr + ToString,
{
    let value = text.parse::<T>().ok()?;
    (value.to_string() == text).then_some(value)
}

fn encode_mac(mac: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in mac {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

fn decode_mac(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let bytes = text.as_bytes();
    let mut mac = [0u8; 32];
    for (index, chunk) in bytes.chunks(2).enumerate() {
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        mac[index] = (hi << 4) | lo;
    }
    Some(mac)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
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

fn prepared_trace(dir: &Path, body: &[u8]) -> std::io::Result<tempfile::NamedTempFile> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(body)?;
    file.as_file().sync_all()?;
    Ok(file)
}

fn publish_trace(dir: &Path, occurrence: &str, body: &[u8]) -> std::io::Result<()> {
    let file = prepared_trace(dir, body)?;
    file.persist_noclobber(dir.join(occurrence))?;
    File::open(dir)?.sync_all()
}

#[cfg(test)]
fn replace_trace(dir: &Path, occurrence: &str, body: &[u8]) -> std::io::Result<()> {
    let file = prepared_trace(dir, body)?;
    file.persist(dir.join(occurrence))?;
    File::open(dir)?.sync_all()
}

fn read_private(path: &Path) -> Option<String> {
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(flags.bits() as i32)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.permissions().mode() & 0o077 != 0 || meta.len() > LIMIT_BYTES {
        return None;
    }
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

fn kept() -> WorldError {
    WorldError::Qualification("cleanup-kept".to_owned())
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    struct ClearRoot;

    impl Drop for ClearRoot {
        fn drop(&mut self) {
            crate::stage_one::set_stage_observation_root(None);
        }
    }

    #[test]
    fn prove_complete_reopens_the_retained_flock_by_occurrence() {
        if std::env::var_os("SIM_WORLD_HOLD_CHILD").is_some() {
            shipped_hold_child();
            return;
        }
        let stage = crate::converge::native_store::private_hold_dir();
        let _clear = ClearRoot;
        crate::stage_one::set_stage_observation_root(Some(stage.clone()));
        let log = open_log("retain-once");
        let occurrence = crate::succeed::occurrence_of(&log);
        crate::stage_one::execute_for(&occurrence).expect("stage owner");
        let document = document(&log);
        let ceiling = super::super::NativeCleanup::silence_ceiling_ns();
        let spare = [1u8; 32];
        super::super::with_native_dir(|| {
            let absent = run(&document);
            assert!(support_9(&absent), "{}", field(&absent, "missing"));
            plant(&occurrence, &super::encode(&occurrence, &[1, 2], 1, &spare));
            let short = run(&document);
            assert!(support_9(&short), "{}", field(&short, "missing"));
            plant(
                &occurrence,
                &super::encode(&occurrence, &[1, 2, ceiling], 1, &spare),
            );
            let silent = run(&document);
            assert!(support_9(&silent), "{}", field(&silent, "missing"));
            plant(
                &occurrence,
                &super::encode("other-occurrence", &[1, 2, 3], 1, &spare),
            );
            let mismatched = run(&document);
            assert!(support_9(&mismatched), "{}", field(&mismatched, "missing"));
            plant(&occurrence, &forged_intervals(&occurrence));
            let integers = run(&document);
            assert!(support_9(&integers), "{}", field(&integers, "missing"));
            plant(&occurrence, &forged_bond(&occurrence));
            let zero_bond = run(&document);
            assert!(support_9(&zero_bond), "{}", field(&zero_bond, "missing"));
            plant(&occurrence, &forged_mac(&occurrence));
            let wrong_bond = run(&document);
            assert!(support_9(&wrong_bond), "{}", field(&wrong_bond, "missing"));
            let root = super::super::native_root().expect("native dir");
            assert!(
                std::env::var_os("SIM_WORLD_NATIVE_DIR").is_none(),
                "parent switched onto the native dir"
            );
            std::fs::remove_file(root.join(super::DIR_NAME).join(&occurrence))
                .expect("drop planted trace");
            shipped_hold(&root, &occurrence);
            let trace = root.join(super::DIR_NAME).join(&occurrence);
            let original = std::fs::read(&trace).expect("producer trace");
            let restored = super::super::reopen_recorded(&occurrence);
            assert!(
                restored.is_some_and(|trace| !trace.holds()),
                "a reopened file counted as the measurement"
            );
            let matched = run(&document);
            assert_eq!(std::fs::read(&trace).expect("completed trace"), original);
            assert!(
                !support_9(&matched),
                "a later completion left support 9 open: {}",
                field(&matched, "missing")
            );
            assert!(
                !field(&matched, "missing").is_empty(),
                "matched flock sealed the open log"
            );
            rewrite_one_interval(&occurrence);
            let altered = run(&document);
            assert!(
                support_9(&altered),
                "altered intervals restored: {}",
                field(&altered, "missing")
            );
            for returned in [
                &absent,
                &short,
                &silent,
                &mismatched,
                &integers,
                &zero_bond,
                &wrong_bond,
                &matched,
                &altered,
            ] {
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

    fn forged_intervals(occurrence: &str) -> String {
        format!("{}\n{occurrence}\n3\n1\n2\n3\n", super::HEADER)
    }

    fn forged_bond(occurrence: &str) -> String {
        format!(
            "{}\nbond 1 {}\n",
            forged_intervals(occurrence).trim_end(),
            "0".repeat(64)
        )
    }

    fn forged_mac(occurrence: &str) -> String {
        format!(
            "{}\nbond 1 {}\n",
            forged_intervals(occurrence).trim_end(),
            "a".repeat(64)
        )
    }

    fn shipped_hold(root: &std::path::Path, occurrence: &str) {
        let mut child = std::process::Command::new(std::env::current_exe().expect("test exe"));
        child.env("SIM_WORLD_HOLD_CHILD", "1");
        child.env("SIM_WORLD_NATIVE_DIR", root);
        child.env("SIM_WORLD_HOLD_OCCURRENCE", occurrence);
        child.arg(
            "completion::native_cleanup::cleanup_retain::tests::prove_complete_reopens_the_retained_flock_by_occurrence",
        );
        child.arg("--exact");
        child.arg("--quiet");
        let output = child.output().expect("spawn hold");
        assert!(
            output.status.success(),
            "shipped hold failed: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn shipped_hold_child() {
        let occurrence = std::env::var("SIM_WORLD_HOLD_OCCURRENCE").expect("occurrence");
        let command = crate::WorldCommandLib::new().expect("command");
        let argv = [
            "sim".to_owned(),
            "measure".to_owned(),
            "hold".to_owned(),
            occurrence.clone(),
        ];
        let measured = crate::command::dispatch_argv(&command, &argv).expect("hold dispatch");
        let Datum::Node { fields, .. } = &measured else {
            panic!("hold record is not a node");
        };
        let found = fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == "occurrence");
        let Some((_, Datum::String(text))) = found else {
            panic!("occurrence missing");
        };
        assert_eq!(text, &occurrence);
    }

    fn rewrite_one_interval(occurrence: &str) {
        let root = super::super::native_root().expect("native dir");
        let path = root.join("cleanup-hold").join(occurrence);
        let text = std::fs::read_to_string(&path).expect("read hold");
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        assert!(lines.len() >= 4, "hold file is short");
        let count: usize = lines[2].parse().expect("count");
        assert!(count >= 3, "hold did not record three intervals");
        let original: u128 = lines[3].parse().expect("gap");
        let replacement = if original == 1 { 2 } else { 1 };
        assert_ne!(replacement, original);
        assert!(replacement < super::super::NativeCleanup::silence_ceiling_ns());
        lines[3] = replacement.to_string();
        let mut body = lines.join("\n");
        body.push('\n');
        assert!(body.contains("bond "), "rewritten hold dropped the bond");
        super::replace_trace(
            path.parent().expect("hold directory"),
            occurrence,
            body.as_bytes(),
        )
        .expect("rewrite");
    }

    fn plant(occurrence: &str, body: &str) {
        let root = super::super::native_root().expect("native dir");
        let dir = super::hold_dir(&root).expect("cleanup owner");
        super::replace_trace(&dir, occurrence, body.as_bytes()).expect("plant");
    }

    pub(super) fn open_log(marker: &str) -> String {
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

    pub(super) fn document(log: &str) -> String {
        let mut text = String::from("sim-world-completion-evidence-v1\nsuccession\n");
        text.push_str(log);
        text.push_str(".\nedge 4 5\nedge 1 2\n");
        text
    }

    pub(super) fn run(document: &str) -> Datum {
        crate::ProveCommandLib::new()
            .run(&[
                "prove".to_owned(),
                "complete".to_owned(),
                document.to_owned(),
            ])
            .expect("complete")
    }

    pub(super) fn support_9(value: &Datum) -> bool {
        field(value, "missing")
            .lines()
            .any(|line| line == "claim 20 support-9")
    }

    pub(super) fn field(value: &Datum, name: &str) -> String {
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

    #[test]
    fn a_padded_count_is_not_the_recorded_trace() {
        let mac = "ab".repeat(32);
        let padded = format!("{}\nocc\n03\n1\n2\n3\nbond 1 {mac}\n", super::HEADER);
        assert!(super::decode("occ", &padded).is_none());
        let canonical = format!("{}\nocc\n3\n1\n2\n3\nbond 1 {mac}\n", super::HEADER);
        let decoded = super::decode("occ", &canonical).expect("canonical count");
        assert_eq!(decoded.intervals, vec![1, 2, 3]);
    }
}

#[cfg(test)]
#[path = "cleanup_retain_pair.rs"]
mod pair;

#[cfg(test)]
#[path = "cleanup_retain_once.rs"]
mod once;
