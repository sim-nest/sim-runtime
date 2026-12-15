// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Replay inputs taken from the fresh command's two stored sides.
//!
//! `recovered` is the token the fresh command recomputed. `compared` is
//! the change sentence that token was checked against. The two strings
//! are a replay pair only when they differ, the token is the first word
//! of the sentence, the token is the succession change, and the sentence
//! is both the succession selection and the bound human selection. Two
//! copies of one string are not that pair. An agreeing pair for a
//! different change is not that pair. An empty human selection is not
//! that pair.

use super::LinuxBoundary;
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

/// A native replay requires both observed sides. Older portable evidence
/// carries one shared digest when it has no stored comparison.
pub(crate) fn replay_accepted(
    boundary: LinuxBoundary,
    state: &str,
    evidence: &str,
    fresh: &Datum,
    human_selection: &str,
) -> bool {
    let state = state.trim();
    let evidence = evidence.trim();
    let human_selection = human_selection.trim();
    if state.is_empty() || evidence.is_empty() || human_selection.is_empty() {
        return false;
    }
    if boundary == LinuxBoundary::Native || rows_store_sides(fresh) {
        let Some((change, selection)) = selected_pair(fresh) else {
            return false;
        };
        return replay_inputs(fresh).is_some_and(|(recovered, compared)| {
            state == recovered.trim()
                && evidence == compared.trim()
                && state == change.trim()
                && evidence == selection.trim()
                && evidence == human_selection
        });
    }
    state == evidence && state == human_selection
}

fn selected_pair(bundle: &Datum) -> Option<(String, String)> {
    let fields = node_fields(bundle, "world/linux-native-v1")?;
    let Datum::Vector(records) = field(fields, "succession")? else {
        return None;
    };
    let mut change = None;
    let mut selection = None;
    let mut count = 0_u32;
    for record in records {
        let Some(row) = node_fields(record, "world/succession-v1") else {
            continue;
        };
        let row_change = string_field(row, "change")?;
        let row_selection = string_field(row, "selection")?;
        if change.as_ref().is_some_and(|found| found != &row_change)
            || selection
                .as_ref()
                .is_some_and(|found| found != &row_selection)
        {
            return None;
        }
        change = Some(row_change);
        selection = Some(row_selection);
        count = count.saturating_add(1);
    }
    if count == 0 {
        return None;
    }
    Some((change?, selection?))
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

    fn succession(change: &str, selection: &str) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "succession-v1"),
            fields: vec![
                (Symbol::new("change"), Datum::String(change.to_owned())),
                (
                    Symbol::new("selection"),
                    Datum::String(selection.to_owned()),
                ),
            ],
        }
    }

    fn bundle(rows: Vec<Datum>, succession_rows: Vec<Datum>) -> Datum {
        Datum::Node {
            tag: Symbol::qualified("world", "linux-native-v1"),
            fields: vec![
                (Symbol::new("fresh"), Datum::Vector(rows)),
                (Symbol::new("succession"), Datum::Vector(succession_rows)),
            ],
        }
    }

    #[test]
    fn agreeing_rows_keep_the_token_and_the_sentence_apart() {
        let sentence = "drift9a bramble provider/marker observed marker-next";
        let selected = vec![
            succession("drift9a", sentence),
            succession("drift9a", sentence),
        ];
        let fresh = bundle(
            vec![row("drift9a", sentence), row("drift9a", sentence)],
            selected.clone(),
        );
        let pair = replay_inputs(&fresh).expect("pair");
        assert_eq!(pair.0, "drift9a");
        assert_eq!(pair.1, sentence);
        assert_ne!(pair.0, pair.1);
        assert!(replay_accepted(
            LinuxBoundary::Native,
            "drift9a",
            sentence,
            &fresh,
            sentence
        ));
        assert!(!replay_accepted(
            LinuxBoundary::Native,
            "drift9a",
            sentence,
            &fresh,
            ""
        ));
        assert!(!replay_accepted(
            LinuxBoundary::Native,
            "drift9a",
            "drift9a",
            &fresh,
            sentence
        ));
        assert!(!replay_accepted(
            LinuxBoundary::Native,
            "f78046f9ce9c28d03d30f59a84707496df31388d991aeeeae95f685fc671f3fb",
            "f78046f9ce9c28d03d30f59a84707496df31388d991aeeeae95f685fc671f3fb",
            &fresh,
            sentence
        ));
        let stored = format!("{sentence}\n");
        let newline = bundle(
            vec![row("drift9a", &stored), row("drift9a", &stored)],
            selected,
        );
        assert!(replay_accepted(
            LinuxBoundary::Native,
            "drift9a",
            &stored,
            &newline,
            sentence
        ));
        assert!(replay_accepted(
            LinuxBoundary::Native,
            "drift9a",
            sentence,
            &newline,
            sentence
        ));
        assert!(!replay_accepted(
            LinuxBoundary::Native,
            "drift9a",
            sentence,
            &newline,
            "other selection"
        ));
        let unrelated = bundle(
            vec![
                row(
                    "other",
                    "other bramble provider/marker observed marker-next",
                ),
                row(
                    "other",
                    "other bramble provider/marker observed marker-next",
                ),
            ],
            vec![
                succession("drift9a", sentence),
                succession("drift9a", sentence),
            ],
        );
        assert!(!replay_accepted(
            LinuxBoundary::Native,
            "other",
            "other bramble provider/marker observed marker-next",
            &unrelated,
            sentence
        ));
    }

    #[test]
    fn a_copied_token_or_a_disagreement_is_not_the_pair() {
        let sentence = "drift9a bramble provider/marker observed marker-next";
        let selected = vec![
            succession("drift9a", sentence),
            succession("drift9a", sentence),
        ];
        let copied = bundle(
            vec![row("drift9a", "drift9a"), row("drift9a", "drift9a")],
            selected.clone(),
        );
        assert!(replay_inputs(&copied).is_none());
        assert!(!replay_accepted(
            LinuxBoundary::Native,
            "drift9a",
            "drift9a",
            &copied,
            sentence
        ));
        let split = bundle(
            vec![row("drift9a", sentence), row("other", sentence)],
            selected,
        );
        assert!(replay_inputs(&split).is_none());
        assert!(!replay_accepted(
            LinuxBoundary::Native,
            "drift9a",
            sentence,
            &split,
            sentence
        ));
    }

    #[test]
    fn only_portable_evidence_accepts_a_shared_digest_without_a_comparison() {
        let fresh = bundle(
            vec![Datum::Node {
                tag: Symbol::qualified("world", "fresh-v1"),
                fields: vec![(Symbol::new("change"), Datum::String("drift9a".to_owned()))],
            }],
            Vec::new(),
        );
        assert!(replay_inputs(&fresh).is_none());
        assert!(!replay_accepted(
            LinuxBoundary::Native,
            "replay-digest",
            "replay-digest",
            &fresh,
            "replay-digest"
        ));
        assert!(replay_accepted(
            LinuxBoundary::Absent,
            "replay-digest",
            "replay-digest",
            &fresh,
            "replay-digest"
        ));
        assert!(!replay_accepted(
            LinuxBoundary::Absent,
            "replay-digest",
            "replay-digest",
            &fresh,
            ""
        ));
        assert!(!replay_accepted(
            LinuxBoundary::Absent,
            "",
            "",
            &fresh,
            "replay-digest"
        ));
        assert!(!replay_accepted(
            LinuxBoundary::Absent,
            "replay-digest",
            "other-digest",
            &fresh,
            "replay-digest"
        ));
    }
}
