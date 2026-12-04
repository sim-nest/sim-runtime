// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One loaded admission through project, diff, why, refusal, and custody.

use super::*;

const PARENT: &str = "(provider \"platform/site/model\") (loader \"loader/static-v1\") (artifact \"lib/world-command\")";
const RECEIPT: &str = "#(world/load-receipt-v1 (provider \"platform/site/model\") (loader \"loader/static-v1\") (artifact \"lib/world-command\"))";
const WHY_LINE: &str = "#(world/explanation-v1 (conclusion \"conclusion/source-api\") (fact \"source/public-api\") (path [\"owner/sim-runtime/sim-lib-world\" \"conclusion/conclusion/source-api\" \"fact/source/public-api\"]))";
const READ_ONLY_LINE: &str =
    "#(world/read-only-v1 (effects 0) (capabilities []) (requires []) (resident true))";
const REFUSAL_LINE: &str = "#(world/refusal-v1 (call \"project\") (reason \"unsupported-pair\"))";
const SOURCE_AFFECTED: &str =
    "(affected [\"conclusion/public-release\" \"conclusion/source-api\"])";

fn require_ok(handoff: &Handoff, what: &str) -> Result<(), WorldError> {
    if handoff.ok {
        Ok(())
    } else {
        Err(WorldError::Qualification(format!(
            "{what} failed {}: {}",
            handoff.detail, handoff.text
        )))
    }
}

fn two_lines<'a>(text: &'a str, what: &str) -> Result<(&'a str, &'a str), WorldError> {
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return Err(WorldError::Qualification(format!("{what} is empty")));
    };
    let Some(second) = lines.next() else {
        return Err(WorldError::Qualification(format!(
            "{what} has one line: {text}"
        )));
    };
    if lines.next().is_some() {
        return Err(WorldError::Qualification(format!(
            "{what} has extra lines: {text}"
        )));
    }
    Ok((first, second))
}

fn assert_receipt(receipt: &str, what: &str) -> Result<(), WorldError> {
    if receipt == RECEIPT {
        Ok(())
    } else {
        Err(WorldError::Qualification(format!(
            "{what} receipt was {receipt}"
        )))
    }
}

fn content_bytes<'a>(line: &'a str, field: &str) -> Result<&'a str, WorldError> {
    let marker = format!("({field} #(core/content-id-v1 (algorithm ");
    let Some(start) = line.find(&marker) else {
        return Err(WorldError::Qualification(format!(
            "missing {field} digest: {line}"
        )));
    };
    let rest = &line[start + marker.len()..];
    let key = "(bytes \"";
    let Some(at) = rest.find(key) else {
        return Err(WorldError::Qualification(format!(
            "missing {field} bytes: {line}"
        )));
    };
    let hex = &rest[at + key.len()..];
    let Some(end) = hex.find('"') else {
        return Err(WorldError::Qualification(format!(
            "open {field} bytes: {line}"
        )));
    };
    if end == 0 {
        return Err(WorldError::Qualification(format!(
            "empty {field} bytes: {line}"
        )));
    }
    Ok(&hex[..end])
}

fn assert_project(text: &str) -> Result<(), WorldError> {
    let (line, receipt) = two_lines(text, "project")?;
    assert_receipt(receipt, "project")?;
    if !line.starts_with("#(world/projection-v1 ")
        || !line.contains(&format!("(kind \"{KIND}\")"))
        || !line.contains(&format!("(fact \"{FACT}\")"))
        || !line.contains(SHAPE)
        || !line.contains("(digest #(core/content-id-v1 ")
    {
        return Err(WorldError::Qualification(format!(
            "project record was {line}"
        )));
    }
    Ok(())
}

fn assert_diff(
    text: &str,
    changed: bool,
    affected: &str,
    equal_bytes: bool,
) -> Result<(), WorldError> {
    let (line, receipt) = two_lines(text, "diff")?;
    assert_receipt(receipt, "diff")?;
    let flag = if changed {
        "(changed true)"
    } else {
        "(changed false)"
    };
    if !line.starts_with("#(world/diff-v1 ") || !line.contains(flag) || !line.contains(affected) {
        return Err(WorldError::Qualification(format!("diff record was {line}")));
    }
    let before = content_bytes(line, "before")?;
    let after = content_bytes(line, "after")?;
    if equal_bytes != (before == after) {
        return Err(WorldError::Qualification(format!(
            "diff bytes equal={} changed={changed}: {line}",
            before == after
        )));
    }
    Ok(())
}

fn assert_why(text: &str) -> Result<(), WorldError> {
    let (line, receipt) = two_lines(text, "why")?;
    assert_receipt(receipt, "why")?;
    if line == WHY_LINE {
        Ok(())
    } else {
        Err(WorldError::Qualification(format!("why record was {line}")))
    }
}

fn assert_read_only(text: &str) -> Result<(), WorldError> {
    let (line, receipt) = two_lines(text, "read-only")?;
    assert_receipt(receipt, "read-only")?;
    if line == READ_ONLY_LINE {
        Ok(())
    } else {
        Err(WorldError::Qualification(format!(
            "read-only record was {line}"
        )))
    }
}

fn assert_hostile(handoff: &Handoff) -> Result<(), WorldError> {
    if handoff.ok || !handoff.detail.contains("unsupported-pair") || handoff.text != REFUSAL_LINE {
        return Err(WorldError::Qualification(format!(
            "hostile result {} {}: {}",
            handoff.ok, handoff.detail, handoff.text
        )));
    }
    if handoff.text.contains("projection-v1") || handoff.text.contains("load-receipt-v1") {
        return Err(WorldError::Qualification(format!(
            "hostile published a result: {}",
            handoff.text
        )));
    }
    Ok(())
}

fn custody_line(call: &str) -> String {
    format!("#(world/custody-v1 (call \"{call}\") (disposition \"done\"))")
}

fn refused_project(reason: &str) -> String {
    format!(
        "#(world/use-v1 (call \"project\") (disposition \"refused\") {PARENT} (reason \"{reason}\"))"
    )
}

fn assert_current_use(line: &str) -> Result<(), WorldError> {
    let prefix = format!(
        "#(world/use-v1 (call \"project\") (disposition \"current\") {PARENT} (value #(world/projection-v1 (kind \"{KIND}\") (fact \"{FACT}\") "
    );
    if line.starts_with(&prefix) && line.contains(SHAPE) && !line.contains("(reason ") {
        Ok(())
    } else {
        Err(WorldError::Qualification(format!("current use was {line}")))
    }
}

fn assert_compose(text: &str) -> Result<(), WorldError> {
    if text.contains("load-receipt-v1") {
        return Err(WorldError::Qualification(format!(
            "compose published a load receipt: {text}"
        )));
    }
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() != 7 {
        return Err(WorldError::Qualification(format!(
            "compose published {} lines: {text}",
            lines.len()
        )));
    }
    assert_current_use(lines[0])?;
    let expected = [
        custody_line("revoke"),
        refused_project("RevocationUnknownOrActive"),
        custody_line("teardown"),
        refused_project("checker owner is not live"),
        custody_line("reopen"),
    ];
    for (index, expected) in expected.iter().enumerate() {
        if lines[index + 1] != expected {
            return Err(WorldError::Qualification(format!(
                "compose line {} was {}: expected {expected}",
                index + 1,
                lines[index + 1]
            )));
        }
    }
    assert_current_use(lines[6])
}

fn composed_custody() -> Result<(), WorldError> {
    let mut session = open_session();
    load_once(&mut session, &["world", "project", KIND, FACT, INPUT])?;
    let project = handoff(&mut session, &["world", "project", KIND, FACT, INPUT])?;
    require_ok(&project, "project")?;
    assert_project(&project.text)?;
    let same = handoff(&mut session, &["world", "diff", KIND, FACT, "one", "one"])?;
    require_ok(&same, "equal diff")?;
    assert_diff(&same.text, false, "(affected [])", true)?;
    let changed = handoff(&mut session, &["world", "diff", KIND, FACT, "one", "two"])?;
    require_ok(&changed, "changed diff")?;
    assert_diff(&changed.text, true, SOURCE_AFFECTED, false)?;
    let why = handoff(&mut session, &["world", "why", CONCLUSION, FACT])?;
    require_ok(&why, "why")?;
    assert_why(&why.text)?;
    let hostile = handoff(
        &mut session,
        &["world", "project", KIND, "fact/not-a-consumer", INPUT],
    )?;
    assert_hostile(&hostile)?;
    let read_only = handoff(&mut session, &["world", "read-only"])?;
    require_ok(&read_only, "read-only")?;
    assert_read_only(&read_only.text)?;
    let compose = handoff(
        &mut session,
        &[
            "world", "compose", "project", KIND, FACT, INPUT, "revoke", "project", KIND, FACT,
            INPUT, "teardown", "project", KIND, FACT, INPUT, "reopen", "project", KIND, FACT,
            INPUT,
        ],
    )?;
    require_ok(&compose, "compose")?;
    assert_compose(&compose.text)?;
    if !entry_exported(&session) {
        return Err(WorldError::Qualification(
            "world export was dropped".to_owned(),
        ));
    }
    let again = handoff(&mut session, &["world", "project", KIND, FACT, INPUT])?;
    require_ok(&again, "retained project")?;
    assert_project(&again.text)
}

#[test]
fn the_loaded_session_closes_custody_without_dropping_the_admission() {
    composed_custody().expect("composed custody");
}
