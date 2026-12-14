// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Wall-clock cold replay of one hundred thousand semantic journal records.
//!
//! The batch is published first. The sample is the shipped `replay` of that
//! stored state, including the verified entry read. Logical time is not a
//! sample. This record does not freeze a ceiling and does not close support 9.

use std::sync::Arc;
use std::time::Instant;

use sim_kernel::{Datum, Symbol};
use sim_lib_journal::{
    Journal, JournalBackend, JournalEntry, JournalError, JournalObject, MemoryBackend, StoredState,
    replay,
};

use crate::WorldError;
use crate::query::{self, HostWork};

/// Semantic records in one cold-replay sample.
pub(crate) const RECORDS: usize = 100_000;

/// One cold replay of [`RECORDS`] semantic records.
pub(crate) struct MeasuredReplay {
    /// Rendered measurement the loaded command returns.
    pub(crate) record: Datum,
}

/// Publishes [`RECORDS`] facts, then times one shipped cold replay.
///
/// # Errors
/// Returns an error when the batch does not reopen, the entry count differs,
/// a second replay disagrees, or a changed object byte is accepted.
pub(crate) fn measure_cold_replay() -> Result<MeasuredReplay, WorldError> {
    let state = publish_records()?;
    let started = Instant::now();
    let replayed = replay(state.clone()).map_err(broke)?.collect::<Vec<_>>();
    let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    if replayed.len() != RECORDS {
        return Err(fault("cold replay record count drifted"));
    }
    let again = replay(state.clone()).map_err(broke)?.collect::<Vec<_>>();
    if again != replayed {
        return Err(fault("cold replay disagreed with its second read"));
    }
    if !corrupt_refuses(&state) {
        return Err(fault("changed journal replay matched the export"));
    }
    let work = HostWork::default();
    Ok(MeasuredReplay {
        record: record(elapsed_ms, work.effects(), work.subprocesses()),
    })
}

fn publish_records() -> Result<StoredState, WorldError> {
    let backend = Arc::new(MemoryBackend::new());
    let journal = Journal::new(Arc::clone(&backend));
    let lease = journal.acquire_lease().map_err(broke)?;
    let kind = Symbol::qualified("world", "fact");
    let mut objects = Vec::with_capacity(RECORDS);
    let mut entries = Vec::with_capacity(RECORDS);
    let mut previous = None;
    for index in 0..RECORDS {
        let sequence = u64::try_from(index).map_err(|_| fault("replay record count"))?;
        let object =
            JournalObject::from_bytes(format!("semantic-record-{sequence:06}").into_bytes());
        let entry = JournalEntry::new(sequence, previous, kind.clone(), vec![object.id.clone()]);
        previous = Some(entry.id.clone());
        objects.push(object);
        entries.push(entry);
    }
    journal
        .publish(&lease, None, objects, entries)
        .map_err(broke)?;
    backend.read_state().map_err(broke)
}

fn corrupt_refuses(state: &StoredState) -> bool {
    let mut corrupt = state.clone();
    let Some(bytes) = corrupt.objects.values_mut().next() else {
        return false;
    };
    if bytes.is_empty() {
        return false;
    }
    bytes[0] ^= 0xff;
    replay(corrupt).is_err()
}

fn record(elapsed_ms: u64, effects: u64, subprocesses: u64) -> Datum {
    let records = u64::try_from(RECORDS).unwrap_or(u64::MAX);
    Datum::Node {
        tag: Symbol::qualified("world", "replay-measure-v1"),
        fields: vec![
            (Symbol::new("command"), Datum::String("replay".to_owned())),
            (Symbol::new("records"), query::count_datum(records)),
            (Symbol::new("elapsed-ms"), query::count_datum(elapsed_ms)),
            (Symbol::new("effects"), query::count_datum(effects)),
            (
                Symbol::new("subprocesses"),
                query::count_datum(subprocesses),
            ),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("corrupt"), Datum::String("refused".to_owned())),
        ],
    }
}

fn fault(text: &str) -> WorldError {
    WorldError::Qualification(text.to_owned())
}

fn broke(error: JournalError) -> WorldError {
    WorldError::Qualification(error.to_string())
}

#[cfg(test)]
mod tests {
    use sim_kernel::Datum;

    use super::RECORDS;

    #[test]
    fn measure_replay_uses_the_shipped_command() {
        let command = crate::WorldCommandLib::new().expect("command");
        let measured = crate::command::dispatch_argv(
            &command,
            &["sim".to_owned(), "measure".to_owned(), "replay".to_owned()],
        )
        .unwrap_or_else(|error| panic!("replay dispatch: {error}"));
        let fields = node(&measured, "world/replay-measure-v1");
        assert_eq!(text(fields, "command"), "replay");
        assert_eq!(count(fields, "records"), u64::try_from(RECORDS).unwrap());
        assert_eq!(text(fields, "corrupt"), "refused");
        assert_eq!(count(fields, "effects"), 0);
        assert_eq!(count(fields, "subprocesses"), 0);
        assert!(flag(fields, "resident"));
        let elapsed = count(fields, "elapsed-ms");
        eprintln!("elapsed-ms {elapsed}");
    }

    fn node<'a>(value: &'a Datum, tag: &str) -> &'a [(sim_kernel::Symbol, Datum)] {
        let Datum::Node { tag: found, fields } = value else {
            panic!("replay record is not a node: {value:?}");
        };
        assert_eq!(found.as_qualified_str(), tag);
        fields
    }

    fn text<'a>(fields: &'a [(sim_kernel::Symbol, Datum)], name: &str) -> &'a str {
        let Datum::String(value) = field(fields, name) else {
            panic!("{name} is not text");
        };
        value
    }

    fn count(fields: &[(sim_kernel::Symbol, Datum)], name: &str) -> u64 {
        let Datum::Number(value) = field(fields, name) else {
            panic!("{name} is not a number");
        };
        value.canonical.parse().expect(name)
    }

    fn flag(fields: &[(sim_kernel::Symbol, Datum)], name: &str) -> bool {
        let Datum::Bool(value) = field(fields, name) else {
            panic!("{name} is not a bool");
        };
        *value
    }

    fn field<'a>(fields: &'a [(sim_kernel::Symbol, Datum)], name: &str) -> &'a Datum {
        fields
            .iter()
            .find(|(symbol, _)| symbol.as_qualified_str() == name)
            .map(|(_, value)| value)
            .unwrap_or_else(|| panic!("missing {name}"))
    }
}
