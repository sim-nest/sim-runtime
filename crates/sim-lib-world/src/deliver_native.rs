// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Zero-work native delivery after one native catalog qualification.
//!
//! The fixed record does not read a service batch. It is a gap until
//! `deliver native` produces a delivery record.

#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};

use sim_kernel::{Datum, Symbol};

use crate::product::DISCLOSURE_FACT;
use crate::query;

use crate::converge::{
    caller_journal::{Delivery, Observation, PreparedWrite},
    native_store,
};

#[cfg(test)]
static SEEN: AtomicBool = AtomicBool::new(false);

#[path = "deliver_destination.rs"]
mod destination;
pub(crate) use destination::read_local_destination;

pub(super) fn catalog(realization: &str, change: Option<&str>) -> Result<Datum, crate::WorldError> {
    let fixed = realization == "native-fixed";
    if change.is_some_and(|id| !crate::converge::caller_journal::change_id(id)) {
        return super::attach_view(caller_gap(realization, "native-unretained"));
    }
    let selection = Delivery::select(change, !fixed);
    if fixed {
        let ready = match selection {
            Some(Delivery::Durable(call)) if change.is_some() => {
                matches!(native_store::named_delivery(&call), Observation::Owned(..))
            }
            Some(Delivery::Durable(call)) => native_store::settled_delivery(&call),
            #[cfg(test)]
            Some(Delivery::Memory) => {
                change.is_none() && !FORCE_UNSEEN.get() && SEEN.load(Ordering::SeqCst)
            }
            _ => false,
        };
        return super::attach_view(fixed_record(ready, change));
    }
    let Some(selection) = selection else {
        return Ok(unretained_gap());
    };
    let named_parent = match &selection {
        Delivery::Durable(call) if change.is_some() => match native_store::named_delivery(call) {
            Observation::Owned(..) => {
                return super::attach_view(retained_record("native", change));
            }
            empty @ (Observation::Absent | Observation::Empty) => {
                Some(PreparedWrite::new(empty, None))
            }
            _ => return Ok(unretained_gap()),
        },
        _ => None,
    };
    let record = super::qualified_catalog("native")?;
    if tag_of(&record) != "world/deliver-v1" {
        return Ok(record);
    }
    match selection {
        Delivery::Memory =>
        {
            #[cfg(test)]
            if change.is_none() {
                SEEN.store(true, Ordering::SeqCst);
            }
        }
        Delivery::Durable(call) => {
            let Some(mut write) = named_parent.or_else(|| native_store::note_prepared(&call))
            else {
                return Ok(unretained_gap());
            };
            pause_before_switch();
            let Some(publication) = call.publish(&mut write) else {
                return Ok(unretained_gap());
            };
            if let Some(settlement) = write.settlement {
                pause_after_switch();
                if !native_store::note_finished(&call, &publication, settlement) {
                    return Ok(unretained_gap());
                }
            }
            // Retain the original delivery bytes for a later recovery.
            // Without this, the journal names the delivery but no
            // `original` payload exists, and `recover native` can only
            // report `payload-absent` for a committed publication.
            // The publish above already committed, so retention is
            // best-effort here: a failed retention must not rewrite a
            // committed delivery into a gap; recovery reports
            // `payload-absent` honestly instead.
            if let Some(id) = change {
                let bytes = crate::command::render(&record).into_bytes();
                let _ = crate::converge::caller_journal::store_payload_committed(
                    "deliver",
                    realization,
                    Some(id),
                    &bytes,
                );
            }
        }
    }
    Ok(record)
}

pub(super) fn unretained_gap() -> Datum {
    caller_gap("native", "native-unretained")
}

#[cfg(test)]
thread_local! {
    static FORCE_UNSEEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn force_catalog_unseen(value: bool) {
    FORCE_UNSEEN.set(value);
}

fn fixed_record(ready: bool, change: Option<&str>) -> Datum {
    if ready {
        retained_record("native", change)
    } else {
        caller_gap("native", "native-uncommitted")
    }
}

/// Looks up a non-native delivery by its selected change.
pub(super) fn retained(realization: &str, change: Option<&str>) -> Option<Datum> {
    let id = change?;
    if !crate::converge::caller_journal::change_id(id) {
        return Some(caller_gap(realization, "native-unretained"));
    }
    if crate::converge::caller_journal::owns("deliver", realization, Some(id)) {
        return Some(retained_record(realization, Some(id)));
    }
    None
}

/// Qualifies one action and nests the local destination observation.
///
/// `action` is the uncertain selector. `dest_selector` and `observed` name
/// the file under `root`. When `change` is set and the file matches, the
/// journal retains those bytes for a later recovery.
///
/// # Errors
/// Returns an error when the action or the destination read cannot be represented.
pub(crate) fn with_destination(
    realization: &str,
    root: &str,
    action: &str,
    desired: &str,
    dest_selector: &str,
    observed: &str,
    change: Option<&str>,
) -> Result<Datum, crate::WorldError> {
    let mut record = super::one(realization, action, desired)?;
    if tag_of(&record) != "world/deliver-v1" {
        return Ok(record);
    }
    let observation = read_local_destination(root, dest_selector, observed)?;
    let matched = observation_matched(&observation);
    push_destination(&mut record, observation);
    let Some(id) = change else {
        return Ok(record);
    };
    if !crate::converge::caller_journal::change_id(id) || !matched {
        return Ok(record);
    }
    if !publish_caller(realization, Some(id), &record) {
        return Ok(unretained_gap());
    }
    let Some(bytes) = std::fs::read(std::path::Path::new(root).join(observed))
        .ok()
        .filter(|bytes| bytes == observed.as_bytes())
    else {
        return Ok(unretained_gap());
    };
    if !crate::converge::caller_journal::store_payload("deliver", realization, Some(id), &bytes) {
        return Ok(unretained_gap());
    }
    Ok(record)
}

fn push_destination(record: &mut Datum, observation: Datum) {
    let Datum::Node { fields, .. } = record else {
        return;
    };
    fields.push((Symbol::new("destination"), observation));
}

fn observation_matched(observation: &Datum) -> bool {
    let Datum::Node { tag, fields } = observation else {
        return false;
    };
    tag.as_qualified_str() == "world/deliver-observation-v1"
        && fields.iter().any(|(symbol, value)| {
            symbol.as_qualified_str() == "matched" && matches!(value, Datum::Bool(true))
        })
}

/// Publishes the delivery the caller selected.
///
/// Only a successful record can publish the selected change.
pub(super) fn publish_caller(realization: &str, change: Option<&str>, record: &Datum) -> bool {
    let Some(id) = change else {
        return true;
    };
    if tag_of(record) != "world/deliver-v1" {
        return true;
    }
    crate::converge::caller_journal::publish("deliver", realization, Some(id))
}

fn retained_record(realization: &str, change: Option<&str>) -> Datum {
    let mut fields = vec![
        (Symbol::new("actions"), Datum::Vector(Vec::new())),
        (Symbol::new("disclosure"), string(DISCLOSURE_FACT)),
        (Symbol::new("effects"), query::count_datum(0)),
        (Symbol::new("noop"), Datum::Bool(true)),
        (Symbol::new("realization"), string(realization)),
        (Symbol::new("resident"), Datum::Bool(true)),
        (Symbol::new("subprocesses"), query::count_datum(0)),
    ];
    if let Some(id) = change {
        fields.push((Symbol::new("change"), string(id)));
        fields.push((
            Symbol::new("publication"),
            string(&format!("deliver/{realization}/{id}")),
        ));
    }
    Datum::Node {
        tag: Symbol::qualified("world", "deliver-v1"),
        fields,
    }
}

fn caller_gap(realization: &str, reason: &str) -> Datum {
    Datum::Node {
        tag: Symbol::qualified("world", "deliver-gap-v1"),
        fields: vec![
            (Symbol::new("effects"), query::count_datum(0)),
            (Symbol::new("realization"), string(realization)),
            (Symbol::new("reason"), string(reason)),
            (Symbol::new("resident"), Datum::Bool(true)),
            (Symbol::new("selector"), string("")),
            (Symbol::new("subprocesses"), query::count_datum(0)),
        ],
    }
}

fn pause_before_switch() {
    #[cfg(test)]
    pause_for(
        "SIM_WORLD_NATIVE_COOPERATE",
        "cooperate-arrived",
        "cooperate-release",
        false,
    );
}

fn pause_after_switch() {
    #[cfg(test)]
    pause_for(
        "SIM_WORLD_NATIVE_COOPERATE_FINISH",
        "cooperate-finish-arrived",
        "cooperate-finish-release",
        true,
    );
}

#[cfg(test)]
fn pause_for(flag: &str, arrived: &str, release_name: &str, after: bool) {
    if std::env::var_os(flag).is_none() {
        return;
    }
    let Some(root) = std::env::var_os("SIM_WORLD_NATIVE_DIR") else {
        return;
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    static BEFORE: AtomicUsize = AtomicUsize::new(0);
    static AFTER: AtomicUsize = AtomicUsize::new(0);
    let ticket = if after {
        AFTER.fetch_add(1, Ordering::SeqCst)
    } else {
        BEFORE.fetch_add(1, Ordering::SeqCst)
    };
    let root = std::path::PathBuf::from(root);
    let _ = std::fs::write(root.join(format!("{arrived}-{ticket}")), b"1\n");
    let started = std::time::Instant::now();
    loop {
        let release = std::fs::read_to_string(root.join(release_name))
            .ok()
            .and_then(|text| text.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let named = root.join(format!("{release_name}-{ticket}")).exists();
        if release > ticket || named {
            break;
        }
        if started.elapsed() > std::time::Duration::from_secs(20) {
            panic!("cooperate release timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn tag_of(record: &Datum) -> String {
    match record {
        Datum::Node { tag, .. } => tag.as_qualified_str(),
        _ => String::new(),
    }
}

fn string(value: &str) -> Datum {
    Datum::String(value.to_owned())
}
