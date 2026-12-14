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

use sim_kernel::Datum;

use super::SUCCESSION_LIMIT;

const OPEN: &str = "succession-open";

pub(crate) fn begin_succession() -> bool {
    let Some(root) = super::root_path() else {
        return false;
    };
    let _ = crate::converge::native_store::ensure_private_root(&root);
    let Some(dir) = super::open_private_dir(&root) else {
        return false;
    };
    super::write_atomic(&dir, OPEN, b"open\n")
}

pub(crate) fn note_if_open(record: Datum) -> Result<Datum, crate::WorldError> {
    note_with_log(record).map(|(record, _written)| record)
}

/// Appends `record` when the log is open and returns the text just written.
///
/// The written text is the succession this record belongs to. A later read
/// of the file is a different observation: another append can land between
/// them. Callers that bind a row to this append use the returned text.
pub(crate) fn note_with_log(record: Datum) -> Result<(Datum, Option<String>), crate::WorldError> {
    if !log_open() || super::publication_is_nested() {
        return Ok((record, None));
    }
    let Some(text) = append(&record) else {
        return Err(crate::WorldError::Qualification(
            "succession-record".to_owned(),
        ));
    };
    Ok((record, Some(text)))
}

pub(crate) fn publish_succession(record: &Datum) -> Option<String> {
    if log_open() {
        append(record)
    } else {
        write_one(record)
    }
}

fn log_open() -> bool {
    let Some(root) = super::root_path() else {
        return false;
    };
    let Some(dir) = super::open_private_dir(&root) else {
        return false;
    };
    super::read_named(&dir, OPEN, 16).is_some()
}

fn write_one(record: &Datum) -> Option<String> {
    let line = one_line(record)?;
    let text = format!("WORLD_VERSION {}\n{line}\n", env!("CARGO_PKG_VERSION"));
    super::write_succession(&text).then_some(text)
}

fn append(record: &Datum) -> Option<String> {
    let line = one_line(record)?;
    let mut rows = existing_rows()?;
    rows.push(line);
    let body = rows.join("\n");
    let text = format!("WORLD_VERSION {}\n{body}\n", env!("CARGO_PKG_VERSION"));
    if text.len() as u64 > SUCCESSION_LIMIT {
        return None;
    }
    super::write_succession(&text).then_some(text)
}

fn existing_rows() -> Option<Vec<String>> {
    let Some(text) = super::read_succession() else {
        return Some(Vec::new());
    };
    if text.is_empty() {
        return Some(Vec::new());
    }
    let mut lines = text.lines();
    let header = lines.next()?;
    let prefix = format!("WORLD_VERSION {}", env!("CARGO_PKG_VERSION"));
    if header != prefix {
        return None;
    }
    let mut rows = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if !line.starts_with("#(") {
            return None;
        }
        rows.push(line.to_owned());
    }
    Some(rows)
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
