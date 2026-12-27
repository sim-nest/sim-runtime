// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use crate::WorldError;
use crate::assay::{GraphMutation, SemanticBatch, judge, refuse_undeclared_read};
use crate::assay_oracle;

thread_local! {
    static REMEMBERED: RefCell<Option<String>> = const { RefCell::new(None) };
    static SWEEPS: Cell<u64> = const { Cell::new(0) };
}

/// Drops the mutant sweep remembered on this thread.
#[cfg(test)]
pub(crate) fn retire_mutant_sweep() {
    REMEMBERED.with(|slot| *slot.borrow_mut() = None);
}

pub(crate) fn ensure_mutants_diverge(batch: &SemanticBatch) -> Result<(), WorldError> {
    let key = batch_key(batch);
    if REMEMBERED.with(|slot| slot.borrow().as_deref() == Some(key.as_str())) {
        return Ok(());
    }
    sweep(batch)?;
    REMEMBERED.with(|slot| *slot.borrow_mut() = Some(key));
    Ok(())
}

fn batch_key(batch: &SemanticBatch) -> String {
    let mut key = format!(
        "{}\n{}\n{}\n{}\n{}",
        batch.subject, batch.facts, batch.requests, batch.effects, batch.subprocesses
    );
    for delta in &batch.deltas {
        key.push('\n');
        key.push_str(delta.delta);
        key.push('\n');
        key.push_str(&delta.revision_delta.to_string());
        for fact in &delta.changed {
            key.push('\n');
            key.push_str(&fact.to_string());
        }
    }
    key
}

fn sweep(batch: &SemanticBatch) -> Result<(), WorldError> {
    SWEEPS.with(|count| count.set(count.get().saturating_add(1)));
    for declaration in 1..=40 {
        let mutant = judge(batch, Some(GraphMutation::Declaration(declaration)))?;
        if assay_oracle::matches(&mutant) {
            return Err(WorldError::Qualification(format!(
                "declaration mutant {declaration} matched the independent oracle"
            )));
        }
    }
    for declaration in 1..=40 {
        let edges = 1 + usize::from(declaration <= 26);
        for edge in 0..edges {
            let mutant = judge(batch, Some(GraphMutation::Edge(declaration, edge)))?;
            if assay_oracle::matches(&mutant) {
                return Err(WorldError::Qualification(format!(
                    "edge mutant {declaration}:{edge} matched the independent oracle"
                )));
            }
        }
    }
    if refuse_undeclared_read(
        "conclusion/40",
        &["stable/40", "change/private-implementation"],
    )
    .is_ok()
    {
        return Err(WorldError::Qualification(
            "hidden dependency was admitted".to_owned(),
        ));
    }
    if refuse_undeclared_read(
        "conclusion/01",
        &["stable/01", "change/private-implementation"],
    )
    .is_err()
    {
        return Err(WorldError::Qualification(
            "declared read was refused".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
fn sweeps() -> u64 {
    SWEEPS.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::{ensure_mutants_diverge, retire_mutant_sweep, sweeps};

    #[test]
    fn a_second_observe_reuses_the_mutant_sweep_until_the_batch_changes() {
        retire_mutant_sweep();
        let start = sweeps();
        crate::assay::observe().expect("cold observe");
        let once = sweeps();
        assert_eq!(once, start + 1, "a cold observe runs the mutant sweep");
        crate::assay::observe().expect("warm observe");
        assert_eq!(sweeps(), once, "the same batch reuses the sweep");
        let mut batch = crate::assay::read_semantics().expect("batch");
        batch.subject.push_str(" changed");
        ensure_mutants_diverge(&batch).expect("changed batch");
        assert_eq!(sweeps(), once + 1, "a changed batch runs the sweep");
        retire_mutant_sweep();
        ensure_mutants_diverge(&batch).expect("retired batch");
        assert_eq!(sweeps(), once + 2, "retirement runs the sweep again");
    }
}
