// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Replay inputs taken from the fresh command's two stored sides.
//!
//! `recovered` is the token the fresh command recomputed. `compared` is
//! the change sentence that token was checked against. The two strings
//! are a replay pair only when they differ and the token is the first
//! word of the sentence. Two copies of one string are not that pair.

use sim_kernel::{Datum, Symbol};

/// Recovered token and compared sentence, when both fresh rows agree.
pub(crate) fn replay_inputs(bundle: &Datum) -> Option<(String, String)> {
    let rows = fresh_rows(bundle)?;
    if rows.len() != 2 {
        return None;
    }
    let first = sides(rows[0])?;
    let second = sides(rows[1])?;
    if first != second || !relation(&first.0, &first.1) {
        return None;
    }
    Some(first)
}

/// Whether the two digest slots carry the fresh pair, or one shared digest
/// when the fresh rows do not store the pair.
pub(crate) fn replay_accepted(state: &str, evidence: &str, fresh: &Datum) -> bool {
    let state = state.trim();
    let evidence = evidence.trim();
    if state.is_empty() || evidence.is_empty() {
        return false;
    }
    if rows_store_sides(fresh) {
        return replay_inputs(fresh).is_some_and(|(recovered, compared)| {
            state == recovered.trim() && evidence == compared.trim()
        });
    }
    state == evidence
}

fn relation(recovered: &str, compared: &str) -> bool {
    let recovered = recovered.trim();
    let compared = compared.trim();
    if recovered.is_empty() || compared.is_empty() || recovered == compared {
        return false;
    }
    if recovered.split_whitespace().nth(1).is_some() {
        return false;
    }
    compared.split_whitespace().next() == Some(recovered)
}

fn rows_store_sides(bundle: &Datum) -> bool {
    fresh_rows(bundle).is_some_and(|rows| {
        rows.iter().any(|fields| {
            field(fields, "recovered").is_some() || field(fields, "compared").is_some()
        })
    })
}

fn fresh_rows(bundle: &Datum) -> Option<Vec<&[(Symbol, Datum)]>> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let Datum::Vector(records) = field(fields, "fresh")? else {
        return None;
    };
    let mut rows = Vec::new();
    for record in records {
        if let Some(row) = node_fields(record, "world/fresh-v1") {
            rows.push(row);
        }
    }
    Some(rows)
}

fn sides(fields: &[(Symbol, Datum)]) -> Option<(String, String)> {
    Some((
        string_field(fields, "recovered")?,
        string_field(fields, "compared")?,
    ))
}

fn string_field(fields: &[(Symbol, Datum)], name: &str) -> Option<String> {
    match field(fields, name) {
        Some(Datum::String(value)) if !value.trim().is_empty() => Some(value.clone()),
        _ => None,
    }
}

fn field<'a>(fields: &'a [(Symbol, Datum)], name: &str) -> Option<&'a Datum> {
    let mut found = None;
    for (symbol, value) in fields {
        if symbol.as_qualified_str() != name {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(value);
    }
    found
}

fn node_fields<'a>(record: &'a Datum, tag: &str) -> Option<&'a [(Symbol, Datum)]> {
    match record {
        Datum::Node { tag: found, fields } if found.as_qualified_str() == tag => Some(fields),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(recovered: &str, compared: &str) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "fresh-v1"),
            fields: vec![
                (Symbol::new("compared"), Datum::String(compared.to_owned())),
                (Symbol::new("linux"), Datum::String("native".to_owned())),
                (
                    Symbol::new("recovered"),
                    Datum::String(recovered.to_owned()),
                ),
            ],
        }
    }

    fn bundle(rows: Vec<Datum>) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![(Symbol::new("fresh"), Datum::Vector(rows))],
        }
    }

    #[test]
    fn agreeing_rows_keep_the_token_and_the_sentence_apart() {
        let sentence = "drift9a bramble provider/marker observed marker-next";
        let fresh = bundle(vec![row("drift9a", sentence), row("drift9a", sentence)]);
        let pair = replay_inputs(&fresh).expect("pair");
        assert_eq!(pair.0, "drift9a");
        assert_eq!(pair.1, sentence);
        assert_ne!(pair.0, pair.1);
        assert!(replay_accepted("drift9a", sentence, &fresh));
        assert!(!replay_accepted("drift9a", "drift9a", &fresh));
        assert!(!replay_accepted(
            "f78046f9ce9c28d03d30f59a84707496df31388d991aeeeae95f685fc671f3fb",
            "f78046f9ce9c28d03d30f59a84707496df31388d991aeeeae95f685fc671f3fb",
            &fresh
        ));
        let stored = format!("{sentence}\n");
        let newline = bundle(vec![row("drift9a", &stored), row("drift9a", &stored)]);
        assert!(replay_accepted("drift9a", &stored, &newline));
        assert!(replay_accepted("drift9a", sentence, &newline));
    }

    #[test]
    fn a_copied_token_or_a_disagreement_is_not_the_pair() {
        let sentence = "drift9a bramble provider/marker observed marker-next";
        let copied = bundle(vec![row("drift9a", "drift9a"), row("drift9a", "drift9a")]);
        assert!(replay_inputs(&copied).is_none());
        assert!(!replay_accepted("drift9a", "drift9a", &copied));
        let split = bundle(vec![row("drift9a", sentence), row("other", sentence)]);
        assert!(replay_inputs(&split).is_none());
        assert!(!replay_accepted("drift9a", sentence, &split));
    }

    #[test]
    fn a_log_without_the_pair_still_accepts_one_shared_digest() {
        let fresh = bundle(vec![Datum::Node {
            tag: Symbol::qualified("world", "fresh-v1"),
            fields: vec![(Symbol::new("change"), Datum::String("drift9a".to_owned()))],
        }]);
        assert!(replay_inputs(&fresh).is_none());
        assert!(replay_accepted("replay-digest", "replay-digest", &fresh));
        assert!(!replay_accepted("", "", &fresh));
        assert!(!replay_accepted("replay-digest", "other-digest", &fresh));
    }
}
