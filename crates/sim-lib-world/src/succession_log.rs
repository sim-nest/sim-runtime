// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Succession log of the records this occurrence's commands returned.
//!
//! The log stays closed until the guest opens it. A closed log keeps the
//! single succession record the succeed command already published. An open
//! log appends each later record the command returned and publishes that
//! whole text. A stage execution that holds the owner record does not
//! append. The specimen returns its datum, and the occurrence stays the
//! digest of the bytes the stage owner already published.

use std::fs::File;

use rustix::fs::{AtFlags, FlockOperation, flock, statat};
use rustix::io::Errno;
use sim_kernel::Datum;

use super::{SUCCESSION_FILE, SUCCESSION_LIMIT};

const OPEN: &str = "succession-open";

/// The guest opened this log. A closed log keeps one succession record.
pub(crate) fn is_open() -> bool {
    let Some(root) = super::root_path() else {
        return false;
    };
    let Some(dir) = super::open_private_dir(&root) else {
        return false;
    };
    matches!(opened(&dir), Some(true))
}

pub(crate) fn begin_succession() -> bool {
    let Some(root) = super::root_path() else {
        return false;
    };
    if !crate::converge::native_store::ensure_private_root(&root) {
        return false;
    }
    let Some(dir) = super::open_private_dir(&root) else {
        return false;
    };
    if flock(&dir, FlockOperation::LockExclusive).is_err() {
        return false;
    }
    match opened(&dir) {
        Some(true) => true,
        Some(false) => super::write_atomic(&dir, OPEN, b"open\n"),
        None => false,
    }
}

pub(crate) fn note_if_open(record: Datum) -> Result<Datum, crate::WorldError> {
    note_with_log(record).map(|(record, _written)| record)
}

/// The returned bytes include the record appended by this call, even when
/// another writer has already appended to the same log.
pub(crate) fn note_with_log(record: Datum) -> Result<(Datum, Option<String>), crate::WorldError> {
    let written = note_records_if_open(&[&record])?;
    Ok((record, written))
}

/// A command that returns multiple pieces of evidence publishes them together.
pub(crate) fn note_records_if_open(
    records: &[&Datum],
) -> Result<Option<String>, crate::WorldError> {
    let Some(dir) = locked_open()? else {
        return Ok(None);
    };
    write_rows(&dir, records, true)
        .map(Some)
        .ok_or_else(record_error)
}

fn locked_open() -> Result<Option<File>, crate::WorldError> {
    if super::publication_is_nested() {
        return Ok(None);
    }
    let Some(dir) = super::root_path().and_then(|root| super::open_private_dir(&root)) else {
        return Ok(None);
    };
    if !opened(&dir).ok_or_else(record_error)? {
        return Ok(None);
    }
    flock(&dir, FlockOperation::LockExclusive).map_err(|_| record_error())?;
    Ok(Some(dir))
}

fn record_error() -> crate::WorldError {
    crate::WorldError::Qualification("succession-record".to_owned())
}

pub(crate) fn publish_succession(record: &Datum) -> Option<String> {
    let Some(root) = super::root_path() else {
        let text = format!(
            "WORLD_VERSION {}\n{}\n",
            env!("CARGO_PKG_VERSION"),
            one_line(record)?
        );
        if text.len() as u64 > SUCCESSION_LIMIT {
            return None;
        }
        super::SUCCESSION.with(|slot| *slot.borrow_mut() = Some(text.clone()));
        return Some(text);
    };
    let dir = super::open_private_dir(&root)?;
    flock(&dir, FlockOperation::LockExclusive).ok()?;
    write_rows(&dir, &[record], opened(&dir)?)
}

fn opened(dir: &File) -> Option<bool> {
    match statat(dir, OPEN, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => (super::read_named(dir, OPEN, 16)? == b"open\n").then_some(true),
        Err(Errno::NOENT) => Some(false),
        Err(_) => None,
    }
}

fn write_rows(dir: &File, records: &[&Datum], append: bool) -> Option<String> {
    let mut text = if append { existing(dir)? } else { header() };
    for record in records {
        push_line(&mut text, &one_line(record)?)?;
    }
    super::write_atomic(dir, SUCCESSION_FILE, text.as_bytes()).then_some(text)
}

/// Bind this command's evidence to the current log under the writer's lock.
/// A retry of that exact observation keeps the existing occurrence.
pub(crate) fn note_selected(
    select: impl FnOnce(&str) -> Option<Datum>,
) -> Result<(), crate::WorldError> {
    let Some(dir) = locked_open()? else {
        return Ok(());
    };
    let mut text = existing(&dir).ok_or_else(record_error)?;
    let Some(record) = select(&text) else {
        return Ok(());
    };
    let line = one_line(&record).ok_or_else(record_error)?;
    if text.lines().any(|row| row == line) {
        return Ok(());
    }
    push_line(&mut text, &line).ok_or_else(record_error)?;
    super::write_atomic(&dir, SUCCESSION_FILE, text.as_bytes())
        .then_some(())
        .ok_or_else(record_error)
}

fn header() -> String {
    format!("WORLD_VERSION {}\n", env!("CARGO_PKG_VERSION"))
}

fn existing(dir: &File) -> Option<String> {
    match statat(dir, SUCCESSION_FILE, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => Some(header()),
        Err(_) => None,
        Ok(_) => {
            let saved =
                String::from_utf8(super::read_named(dir, SUCCESSION_FILE, SUCCESSION_LIMIT)?)
                    .ok()?;
            if saved.is_empty() {
                return Some(header());
            }
            let rows = saved.strip_prefix(&header())?;
            (saved.ends_with('\n')
                && rows
                    .lines()
                    .all(|row| row.is_empty() || row.starts_with("#(")))
            .then_some(saved)
        }
    }
}

fn push_line(text: &mut String, line: &str) -> Option<()> {
    if text.len().checked_add(line.len() + 1)? > SUCCESSION_LIMIT as usize {
        return None;
    }
    text.push_str(line);
    text.push('\n');
    Some(())
}

fn one_line(record: &Datum) -> Option<String> {
    let line = crate::command_steps::render(record);
    if line.is_empty() || line.bytes().any(|byte| byte == b'\n' || byte == b'\r') {
        return None;
    }
    Some(line)
}

#[cfg(test)]
mod tests {
    use sim_kernel::{Datum, Symbol};

    #[test]
    fn native_batches_preserve_other_writers_and_refuse_the_whole_oversize_append() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearHold(root.clone());
        super::super::set_root(Some(root.clone()));
        assert!(super::begin_succession());
        let pair = |n| {
            format!(
                "{}\n{}\n",
                crate::command::render(&node(&format!("first-{n}"))),
                crate::command::render(&node(&format!("second-{n}")))
            )
        };
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for n in 0..8 {
                let root = root.clone();
                let start = &start;
                scope.spawn(move || {
                    super::super::set_root(Some(root));
                    start.wait();
                    let a = node(&format!("first-{n}"));
                    let b = node(&format!("second-{n}"));
                    let log = super::note_records_if_open(&[&a, &b])
                        .expect("append")
                        .expect("open");
                    assert!(log.ends_with(&pair(n)));
                });
            }
        });
        let before = super::super::read_succession().expect("concurrent rows");
        assert_eq!(before.lines().count(), 17);
        for n in 0..8 {
            assert!(before.contains(&pair(n)));
        }
        let too_long = Datum::String("x".repeat(super::SUCCESSION_LIMIT as usize));
        assert!(super::note_records_if_open(&[&node("partial"), &too_long]).is_err());
        assert_eq!(super::super::read_succession().as_ref(), Some(&before));
        std::fs::write(root.join(super::SUCCESSION_FILE), b"unreadable record").unwrap();
        assert!(super::note_if_open(node("replacement")).is_err());
        assert_eq!(
            std::fs::read(root.join(super::SUCCESSION_FILE)).unwrap(),
            b"unreadable record"
        );
    }

    #[test]
    fn an_open_log_keeps_each_record_and_a_closed_log_keeps_one() {
        let root = crate::converge::native_store::private_hold_dir();
        super::super::set_root(Some(root.clone()));
        let closed = super::publish_succession(&node("succession-v1")).expect("closed");
        assert_eq!(closed.matches("#(world/succession-v1 ").count(), 1);
        assert!(super::begin_succession());
        let opened = super::publish_succession(&node("succession-v1")).expect("opened");
        assert_eq!(opened.matches("#(world/succession-v1 ").count(), 2);
        super::note_if_open(node("fresh-v1")).expect("fresh");
        let retained = super::super::read_succession().expect("retained");
        assert_eq!(retained.matches("#(world/succession-v1 ").count(), 2);
        assert_eq!(retained.matches("#(world/fresh-v1 ").count(), 1);
        assert!(retained.starts_with(&format!("WORLD_VERSION {}\n", env!("CARGO_PKG_VERSION"))));
        super::super::set_root(None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_open_log_keeps_two_native_succession_rows_and_two_fresh_rows() {
        let root = crate::converge::native_store::private_hold_dir();
        let _clear = ClearHold(root.clone());
        super::super::set_root(Some(root));
        assert!(super::begin_succession());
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
        let change = "drift9a bramble provider/marker observed marker-next";
        for _ in 0..2 {
            let record = crate::succeed::run(export, change).expect("succession");
            super::publish_succession(&record).expect("publish");
        }
        crate::fresh::run(export, change).expect("first fresh");
        crate::fresh::run(export, change).expect("second fresh");
        let retained = super::super::read_succession().expect("retained");
        assert_eq!(
            retained.matches("#(world/succession-v1 ").count(),
            2,
            "{retained}"
        );
        assert_eq!(
            retained.matches("#(world/fresh-v1 ").count(),
            2,
            "{retained}"
        );
        assert_eq!(
            retained.matches("(closed \"linux\")").count(),
            2,
            "{retained}"
        );
        assert_eq!(
            retained.matches("(linux \"native\")").count(),
            4,
            "{retained}"
        );
        assert!(
            !retained.contains("support-10"),
            "the log is not a seal: {retained}"
        );
    }

    #[test]
    fn a_stage_hold_keeps_the_open_succession_record() {
        let root = crate::converge::native_store::private_hold_dir();
        super::super::set_root(Some(root.clone()));
        assert!(super::begin_succession());
        let owned = super::publish_succession(&hold_node()).expect("owner record");
        let held = super::super::PublicationHold::enter();
        super::note_if_open(hold_node()).expect("nested note");
        drop(held);
        assert_eq!(super::super::read_succession().expect("after note"), owned);
        let _cold = crate::prove::stage_one::cold_stage::execute_for("hold-1");
        assert_eq!(super::super::read_succession().expect("after cold"), owned);
        super::super::set_root(None);
        let _ = std::fs::remove_dir_all(root);
    }

    fn hold_node() -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "fresh-v1"),
            fields: vec![(Symbol::new("change"), Datum::String("hold-1".to_owned()))],
        }
    }

    fn node(tag: &str) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", tag),
            fields: vec![(
                Symbol::new("change"),
                Datum::String("aspen-glow-10".to_owned()),
            )],
        }
    }

    struct ClearHold(std::path::PathBuf);

    impl Drop for ClearHold {
        fn drop(&mut self) {
            super::super::set_root(None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
