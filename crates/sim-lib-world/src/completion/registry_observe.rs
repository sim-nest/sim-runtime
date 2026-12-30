// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One crates.io sparse-index checksum, read by this process.
//!
//! The observation is the checksum line the registry serves for one
//! crate name and version. A file on disk is not that observation.
//! Proxy environment variables are ignored. Redirects are refused.
//! Any failure, including a second row for the same version, returns
//! nothing.

use std::io::Read;
use std::time::Duration;

const HOST: &str = "index.crates.io";
const BODY_LIMIT: u64 = 1_048_576;
const TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) fn observe(name: &str, version: &str) -> Option<String> {
    if !crate_token(version) {
        return None;
    }
    cksum_in_body(&index_body(name)?, name, version)
}

fn index_body(name: &str) -> Option<String> {
    let url = registry_url(name)?;
    let response = agent().get(&url).call().ok()?;
    if response.status() != 200 {
        return None;
    }
    let mut body = Vec::new();
    response
        .into_reader()
        .take(BODY_LIMIT + 1)
        .read_to_end(&mut body)
        .ok()?;
    if u64::try_from(body.len()).unwrap_or(u64::MAX) > BODY_LIMIT {
        return None;
    }
    String::from_utf8(body).ok()
}

#[cfg(test)]
pub(crate) const PUBLISHED_WORLD_FIXTURE: &str = "0.1.37";

#[cfg(test)]
pub(crate) struct PublishedFixture<'a> {
    pub(crate) version: &'a str,
    pub(crate) checksum: String,
}

/// Use the actual candidate once published. Before publication the same
/// layout comparisons use a genuine archive and must refuse it for the
/// running candidate. A missed index read is retried within a fixed
/// bound. The first body is kept, and both checksums come from that body.
#[cfg(test)]
pub(crate) fn published_fixtures<'a>(
    previous: &'a str,
    candidate: &'a str,
) -> [PublishedFixture<'a>; 2] {
    let name = env!("CARGO_PKG_NAME");
    fixtures_from_reads(previous, candidate, name, || index_body(name))
}

#[cfg(test)]
const FIXTURE_INDEX_READS: u8 = 3;

#[cfg(test)]
fn fixtures_from_reads<'a>(
    previous: &'a str,
    candidate: &'a str,
    name: &str,
    read: impl FnMut() -> Option<String>,
) -> [PublishedFixture<'a>; 2] {
    let body = first_index_body(read, FIXTURE_INDEX_READS).expect("fetch published fixture index");
    fixture_rows(&body, name, previous, candidate).unwrap_or_else(|version| {
        panic!("missing or invalid registry checksum for {name} {version}")
    })
}

/// Return the first index body. A miss is not a body. Stop at the bound.
#[cfg(test)]
fn first_index_body(mut read: impl FnMut() -> Option<String>, bound: u8) -> Option<String> {
    let mut reads = 0u8;
    while reads < bound {
        reads += 1;
        if let Some(body) = read() {
            return Some(body);
        }
    }
    None
}

#[cfg(test)]
fn fixture_rows<'a>(
    body: &str,
    name: &str,
    previous: &'a str,
    candidate: &'a str,
) -> Result<[PublishedFixture<'a>; 2], &'a str> {
    let row = |version: &'a str| {
        cksum_in_body(body, name, version)
            .map(|checksum| PublishedFixture { version, checksum })
            .ok_or(version)
    };
    let baseline = row(PUBLISHED_WORLD_FIXTURE)?;
    let selected = if candidate != baseline.version
        && body
            .lines()
            .any(|line| json_string(line, "vers") == Some(candidate))
    {
        row(candidate)?
    } else {
        baseline
    };
    Ok([row(previous)?, selected])
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .https_only(true)
        .redirects(0)
        .timeout(TIMEOUT)
        .timeout_connect(TIMEOUT)
        .try_proxy_from_env(false)
        .user_agent("sim-lib-world")
        .build()
}

fn registry_url(name: &str) -> Option<String> {
    let path = index_path(name)?;
    Some(format!("https://{HOST}/{path}"))
}

fn index_path(name: &str) -> Option<String> {
    if !crate_token(name) {
        return None;
    }
    let path = match name.len() {
        1 => format!("1/{name}"),
        2 => format!("2/{name}"),
        3 => format!("3/{}/{name}", &name[..1]),
        _ => format!("{}/{}/{name}", &name[..2], &name[2..4]),
    };
    if path.contains("//") || path.split('/').any(|part| part.is_empty() || part == "..") {
        return None;
    }
    Some(path)
}

fn cksum_in_body(body: &str, name: &str, version: &str) -> Option<String> {
    let mut found = None;
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if json_string(line, "name") != Some(name) || json_string(line, "vers") != Some(version) {
            continue;
        }
        let cksum = json_string(line, "cksum")?;
        if !is_hex64(cksum) {
            return None;
        }
        if found.replace(cksum.to_owned()).is_some() {
            return None;
        }
    }
    found
}

fn json_string<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let pattern = format!("\"{key}\"");
    let at = line.find(&pattern)?;
    let rest = line[at + pattern.len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    if rest[..end].contains('\\') {
        return None;
    }
    Some(&rest[..end])
}

fn crate_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 64
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_'))
}

fn is_hex64(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::panic::AssertUnwindSafe;

    use super::{
        FIXTURE_INDEX_READS, PUBLISHED_WORLD_FIXTURE, cksum_in_body, fixture_rows,
        fixtures_from_reads, index_path, registry_url,
    };

    const OLDER: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const SELECTED: &str = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";

    #[test]
    fn both_fixture_archives_bind_to_the_selected_index_response() {
        let name = "sim-lib-world";
        let previous = "0.1.36";
        let candidate = "0.1.38";
        let entry = |version: &str, digest: &str| {
            format!(r#"{{"name":"{name}","vers":"{version}","cksum":"{digest}"}}"#)
        };
        let body = format!(
            "{}\n{}",
            entry(previous, OLDER),
            entry(PUBLISHED_WORLD_FIXTURE, SELECTED)
        );
        let [prior, selected] = fixture_rows(&body, name, previous, candidate).unwrap();
        assert_eq!((prior.version, prior.checksum.as_str()), (previous, OLDER));
        assert_eq!(
            (selected.version, selected.checksum.as_str()),
            (PUBLISHED_WORLD_FIXTURE, SELECTED)
        );
        let candidate_checksum = "ab".repeat(32);
        let published = format!("{body}\n{}", entry(candidate, &candidate_checksum));
        let [prior, selected] = fixture_rows(&published, name, previous, candidate).unwrap();
        assert_eq!((prior.version, prior.checksum.as_str()), (previous, OLDER));
        assert_eq!(
            (selected.version, selected.checksum.as_str()),
            (candidate, candidate_checksum.as_str())
        );
        let conflicting = format!("{published}\n{}", entry(candidate, SELECTED));
        assert!(
            matches!(fixture_rows(&conflicting, name, previous, candidate), Err(v) if v == candidate)
        );
    }

    #[test]
    fn a_missed_read_keeps_one_index_body_for_both_checksums() {
        let name = "sim-lib-world";
        let previous = "0.1.36";
        let candidate = "0.1.38";
        let entry = |version: &str, digest: &str| {
            format!(r#"{{"name":"{name}","vers":"{version}","cksum":"{digest}"}}"#)
        };
        let baseline = format!(
            "{}\n{}",
            entry(previous, OLDER),
            entry(PUBLISHED_WORLD_FIXTURE, SELECTED)
        );
        let reads = Cell::new(0u8);
        let [prior, selected] = fixtures_from_reads(previous, candidate, name, || {
            let n = reads.get() + 1;
            reads.set(n);
            assert!(n < FIXTURE_INDEX_READS, "a live body stops the retry");
            if n == 1 { None } else { Some(baseline.clone()) }
        });
        assert_eq!(reads.get(), 2);
        assert_eq!((prior.version, prior.checksum.as_str()), (previous, OLDER));
        assert_eq!(
            (selected.version, selected.checksum.as_str()),
            (PUBLISHED_WORLD_FIXTURE, SELECTED)
        );

        let candidate_checksum = "ab".repeat(32);
        let published = format!("{baseline}\n{}", entry(candidate, &candidate_checksum));
        let reads = Cell::new(0u8);
        let [prior, selected] = fixtures_from_reads(previous, candidate, name, || {
            let n = reads.get() + 1;
            reads.set(n);
            assert_eq!(n, 1, "the first body is the only response");
            Some(published.clone())
        });
        assert_eq!(reads.get(), 1);
        assert_eq!((prior.version, prior.checksum.as_str()), (previous, OLDER));
        assert_eq!(
            (selected.version, selected.checksum.as_str()),
            (candidate, candidate_checksum.as_str())
        );

        let reads = Cell::new(0u8);
        let missed = std::panic::catch_unwind(AssertUnwindSafe(|| {
            fixtures_from_reads(previous, candidate, name, || {
                reads.set(reads.get() + 1);
                None
            })
        }));
        let Err(payload) = missed else {
            panic!("a total miss still fails closed");
        };
        // Downcast on the box. A reference to the box coerces to the box
        // itself and hides the String payload of expect.
        let text = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("");
        assert!(text.contains("fetch published fixture index"), "{text}");
        assert_eq!(reads.get(), FIXTURE_INDEX_READS);
    }

    #[test]
    fn the_sparse_path_stays_inside_the_registry_host() {
        assert_eq!(
            index_path("sim-lib-world").as_deref(),
            Some("si/m-/sim-lib-world")
        );
        assert_eq!(
            registry_url("sim-lib-world").as_deref(),
            Some("https://index.crates.io/si/m-/sim-lib-world")
        );
        assert!(index_path("sim/lib").is_none());
        assert!(index_path("").is_none());
        assert!(index_path("..").is_none());
    }

    #[test]
    fn the_index_body_selects_one_version() {
        let body = format!(
            "{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.36\",\"cksum\":\"{OLDER}\"}}\n{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.37\",\"cksum\":\"{SELECTED}\"}}\n"
        );
        assert_eq!(
            cksum_in_body(&body, "sim-lib-world", "0.1.37").as_deref(),
            Some(SELECTED)
        );
        assert_eq!(
            cksum_in_body(&body, "sim-lib-world", "0.1.36").as_deref(),
            Some(OLDER)
        );
        let doubled = format!(
            "{body}{{\"name\":\"sim-lib-world\",\"vers\":\"0.1.37\",\"cksum\":\"{OLDER}\"}}\n"
        );
        assert!(cksum_in_body(&doubled, "sim-lib-world", "0.1.37").is_none());
        assert!(cksum_in_body("not-json\n", "sim-lib-world", "0.1.37").is_none());
        let upper = body.replace(SELECTED, &SELECTED.to_ascii_uppercase());
        assert!(cksum_in_body(&upper, "sim-lib-world", "0.1.37").is_none());
    }

    #[test]
    #[ignore = "serial-observe"]
    fn crates_io_observations_of_two_versions_differ() {
        let older = super::observe("sim-lib-world", "0.1.36").expect("0.1.36");
        let selected = super::observe("sim-lib-world", "0.1.37").expect("0.1.37");
        assert!(is_lower_hex(&older), "{older}");
        assert!(is_lower_hex(&selected), "{selected}");
        assert_ne!(older, selected);
    }

    fn is_lower_hex(text: &str) -> bool {
        super::is_hex64(text)
    }
}
