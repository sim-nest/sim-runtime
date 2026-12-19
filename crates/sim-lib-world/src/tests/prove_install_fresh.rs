// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fresh-process proof that `sim prove complete` hashes the installer extract.

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

const TEST: &str = "prove_command::prove_complete::tests::prove_install_fresh::a_fresh_process_admits_the_installer_prefix";

struct InstallFixture(PathBuf);

impl Drop for InstallFixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_fresh_process_admits_the_installer_prefix() {
    if std::env::var_os("LC11_INSTALL_CHILD").is_some() {
        fresh_child();
        return;
    }
    // Prediction, written before the run.
    // A copied binary whose parent directory is named bin hashes the
    // extract beside that prefix. A checksum file leaves claim 21
    // unpublished-git-source and omits release-missing. A sparse-index
    // row written beside that archive also leaves the crate unpublished.
    // A binary under root/bin hashes the extract under
    // cargo-home/registry/src and omits release-missing. A registry-binding
    // file whose checksum is that archive still leaves
    // unpublished-git-source for both layouts. A different checksum leaves
    // unpublished-git-source and still omits release-missing.
    // claim-unproved stays. claim 21 support-10 stays. Removing the
    // binding and both registry trees emits release-missing. Only a
    // published archive whose source built this binary can discharge the
    // release. A same-version archive with different bytes stays uncredited
    // with or without the installer checksum file. A previous-version
    // binding is replaced. A planted current-version digest stays.
    // An older binding beside the install root does not hide the binding
    // release-install writes for root/bin. An older writer does not replace
    // that newer binding. claim-unproved stays.
    // The harness binary, whose parent is not bin, supplies nothing. The
    // compile-time crate directory is not consulted.
    let prefix = crate::converge::native_store::private_hold_dir();
    let _fixture = InstallFixture(prefix.clone());
    // Cargo may relink this harness while the stage owner is running.
    // Open the process image itself on Linux, then use that fixed copy
    // for both installer layouts.
    #[cfg(target_os = "linux")]
    let executable = PathBuf::from("/proc/self/exe");
    #[cfg(not(target_os = "linux"))]
    let executable = std::env::current_exe().expect("exe");
    let copied = copy_exe(&executable, &prefix.join("bin"));
    let _clear = super::ClearRoot;
    crate::stage_one::set_stage_observation_root(Some(prefix.clone()));
    assert!(
        crate::completion::installer_publication().is_empty(),
        "the harness binary published from the compile-time directory"
    );
    let digest = plant(&prefix);
    let log = super::install_command_log();
    let occurrence = super::succession_id(&log);
    crate::stage_one::execute_for(&occurrence).expect("stage owner");
    let document = super::document(&log, None);
    let doc_path = prefix.join("document.txt");
    fs::write(&doc_path, &document).expect("document");
    let mut doc_perms = fs::metadata(&doc_path)
        .expect("document meta")
        .permissions();
    doc_perms.set_mode(0o600);
    fs::set_permissions(&doc_path, doc_perms).expect("document mode");
    let installer = spawn(&copied, &prefix, &doc_path, "installer");
    expect_mode(&installer, "installer", Credit::Unpublished);
    fs::remove_file(extract(&prefix, env!("CARGO_PKG_VERSION")).join(".cargo-checksum.json"))
        .expect("checksum");
    write_cache(&prefix, &digest);
    let cache = spawn(&copied, &prefix, &doc_path, "cache");
    expect_mode(&cache, "cache", Credit::Unpublished);
    let split_digest = plant_under(&prefix.join("cargo-home/registry"));
    assert_eq!(split_digest, digest);
    let split_bin = copy_exe(&copied, &prefix.join("root/bin"));
    let split = spawn(&split_bin, &prefix, &doc_path, "split");
    expect_mode(&split, "split", Credit::Unpublished);
    assert!(
        prefix
            .parent()
            .and_then(|parent| fs::symlink_metadata(parent.join("registry-binding")).err())
            .is_some(),
        "a binding outside this hold would hide the retained file"
    );
    write_planted_binding(&prefix, &digest);
    let bound = spawn(&copied, &prefix, &doc_path, "bound");
    expect_mode(&bound, "bound", Credit::Unpublished);
    let splitbound = spawn(&split_bin, &prefix, &doc_path, "splitbound");
    expect_mode(&splitbound, "splitbound", Credit::Unpublished);
    fs::remove_file(prefix.join("registry-binding")).expect("binding");
    let other = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
    assert_ne!(other, digest);
    write_planted_binding(&prefix, other);
    let mismatch = spawn(&copied, &prefix, &doc_path, "mismatch");
    expect_mode(&mismatch, "mismatch", Credit::Unpublished);
    fs::remove_file(prefix.join("registry-binding")).expect("binding");
    fs::remove_dir_all(prefix.join("registry")).expect("registry");
    fs::remove_dir_all(prefix.join("cargo-home")).expect("cargo-home");
    let absent = spawn(&copied, &prefix, &doc_path, "absent");
    expect_mode(&absent, "absent", Credit::Missing);
    // The installer can verify another real release. Completion still
    // needs the release of the World binary running this proof.
    let [previous, selected] =
        crate::completion::published_fixtures("0.1.36", env!("CARGO_PKG_VERSION"));
    let older = previous.version;
    assert_ne!(older, env!("CARGO_PKG_VERSION"));
    let prior = fetch_published_crate(&previous);
    plant_published(&prefix.join("registry"), older, &prior);
    let wrong = spawn(&copied, &prefix, &doc_path, "older");
    expect_mode(&wrong, "older", Credit::Missing);
    assert!(String::from_utf8_lossy(&wrong.stdout).contains(&format!(
        "FRESH_INSTALL_RELEASE world/release-install-v1 {}",
        sha256(&prior)
    )));
    fs::remove_dir_all(prefix.join("registry")).expect("old extract");
    fs::remove_file(prefix.join("registry-binding")).expect("older binding");
    let version = selected.version;
    let matching = version == env!("CARGO_PKG_VERSION");
    let archive = fetch_published_crate(&selected);
    let fixture_source = plant_published(&prefix.join("registry"), version, &archive);
    let compiled_source = option_env!("SIM_WORLD_PACKAGED_SOURCE").filter(|id| !id.is_empty());
    let archive_credit = if !matching {
        Credit::Missing
    } else if compiled_source == Some(fixture_source.as_str()) {
        Credit::Published
    } else {
        Credit::Unpublished
    };
    let published = spawn(&copied, &prefix, &doc_path, "published");
    expect_mode(&published, "published", archive_credit);
    fs::remove_file(prefix.join("registry-binding")).expect("published binding");
    fs::remove_file(extract(&prefix, version).join(".cargo-checksum.json")).expect("checksum");
    let bare = spawn(&copied, &prefix, &doc_path, "bare");
    expect_mode(&bare, "bare", archive_credit);
    fs::remove_file(prefix.join("registry-binding")).expect("bare binding");
    write_version_binding(&prefix, "0.0.1", other);
    let upgrade = spawn(&copied, &prefix, &doc_path, "upgrade");
    expect_mode(&upgrade, "upgrade", archive_credit);
    fs::remove_file(prefix.join("registry-binding")).expect("upgrade binding");
    write_version_binding(&prefix, version, other);
    let held = spawn(&copied, &prefix, &doc_path, "held");
    expect_mode(
        &held,
        "held",
        if matching {
            Credit::Unpublished
        } else {
            Credit::Missing
        },
    );
    let held_body = fs::read_to_string(prefix.join("registry-binding")).expect("held binding");
    assert!(
        held_body.contains(&format!("cksum {other}")),
        "release-install replaced the current version"
    );
    fs::remove_file(prefix.join("registry-binding")).expect("held binding");
    write_version_binding(&prefix, "0.0.1", other);
    plant_published(&prefix.join("cargo-home/registry"), version, &archive);
    let moved = spawn(&split_bin, &prefix, &doc_path, "moved");
    expect_mode(&moved, "moved", archive_credit);
    let moved_out = String::from_utf8_lossy(&moved.stdout);
    let published_sha = sha256(&archive);
    assert!(
        moved_out.contains(&format!(
            "FRESH_INSTALL_RELEASE world/release-install-v1 {published_sha}"
        )),
        "{moved_out}"
    );
    assert!(!moved_out.contains("release-install-gap-v1"), "{moved_out}");
    let parent_body = fs::read_to_string(prefix.join("registry-binding")).expect("parent");
    assert!(parent_body.contains("version 0.0.1"), "{parent_body}");
    let err = crate::completion::plant_binding(
        &prefix.join("root"),
        env!("CARGO_PKG_NAME"),
        "0.0.1",
        other,
    )
    .expect_err("older writer");
    assert_eq!(err, "binding exists");
    let active_body =
        fs::read_to_string(prefix.join("root/registry-binding")).expect("active binding");
    assert!(active_body.contains(&format!("version {version}")));
    assert!(!active_body.contains("version 0.0.1"), "{active_body}");
    let settled = spawn(&split_bin, &prefix, &doc_path, "settled");
    expect_mode(&settled, "settled", archive_credit);
}

fn fresh_child() {
    let root = std::env::var("LC11_STAGE_ROOT").expect("stage root");
    crate::stage_one::set_stage_observation_root(Some(PathBuf::from(root)));
    let doc = fs::read_to_string(std::env::var("LC11_STAGE_DOC").expect("document")).expect("read");
    let mode = std::env::var("LC11_INSTALL_MODE").expect("mode");
    if matches!(mode.as_str(), "moved" | "older") {
        let datum = crate::release::observe_compiled().expect("installed archive");
        println!("FRESH_INSTALL_RELEASE {}", release_line(&datum));
    } else if matches!(mode.as_str(), "published" | "bare" | "upgrade" | "held") {
        let _ = crate::release::observe_compiled();
    }
    let returned = super::run(&doc);
    let missing = super::field(&returned, "missing");
    let domain = super::field(&returned, "domain");
    let exe = std::env::current_exe().expect("exe");
    let parent = exe
        .parent()
        .and_then(|path| path.file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("");
    println!("FRESH_INSTALL_MODE {mode}");
    println!("FRESH_INSTALL_DOMAIN [{domain}]");
    println!("FRESH_INSTALL_PARENT {parent}");
    println!("FRESH_INSTALL_EXE {}", exe.display());
    println!("FRESH_INSTALL_MISSING {}", missing.replace('\n', " | "));
}

fn spawn(exe: &Path, stage: &Path, document: &Path, mode: &str) -> std::process::Output {
    // A hosted runner can return ETXTBSY while this binary is busy.
    let mut attempt = 0u32;
    loop {
        match Command::new(exe)
            .env("LC11_INSTALL_CHILD", "1")
            .env("LC11_STAGE_ROOT", stage)
            .env("LC11_STAGE_DOC", document)
            .env("LC11_INSTALL_MODE", mode)
            .arg("--exact")
            .arg(TEST)
            .arg("--nocapture")
            .output()
        {
            Ok(output) => return output,
            Err(err) if executable_busy(&err) && attempt < 7 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(25 * u64::from(attempt)));
            }
            Err(err) => panic!("fresh process: {err}"),
        }
    }
}

fn executable_busy(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::ExecutableFileBusy
}

#[test]
fn a_busy_executable_is_retryable_and_a_missing_file_is_not() {
    let busy = std::io::Error::from_raw_os_error(26);
    assert_eq!(busy.kind(), std::io::ErrorKind::ExecutableFileBusy);
    assert!(executable_busy(&busy));
    let missing = std::io::Error::from_raw_os_error(2);
    assert!(!executable_busy(&missing));
}

#[derive(Clone, Copy, PartialEq)]
enum Credit {
    Missing,
    Unpublished,
    Published,
}

fn expect_mode(output: &std::process::Output, mode: &str, expected: Credit) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{mode} status {}\n{stdout}\n{stderr}",
        output.status
    );
    assert!(
        stdout.contains(&format!("FRESH_INSTALL_MODE {mode}")),
        "{stdout}"
    );
    assert!(stdout.contains("FRESH_INSTALL_DOMAIN []"), "{stdout}");
    assert!(stdout.contains("FRESH_INSTALL_PARENT bin"), "{stdout}");
    let missing = stdout
        .lines()
        .find(|line| line.starts_with("FRESH_INSTALL_MISSING "))
        .unwrap_or("");
    assert!(
        missing.contains("claim 20 support-9"),
        "support 9 cleared\n{missing}"
    );
    assert!(
        missing.contains("claim 21 support-10"),
        "support 10 cleared\n{missing}"
    );
    assert_eq!(
        missing.contains("claim 21 release-missing"),
        expected == Credit::Missing,
        "{mode}: {missing}"
    );
    assert_eq!(
        missing.contains("claim 21 unpublished-git-source:sim-lib-world"),
        expected == Credit::Unpublished,
        "{mode}: {missing}"
    );
    assert!(
        missing.contains("claim 21 claim-unproved"),
        "{mode}: {missing}"
    );
}

fn copy_exe(source: &Path, bin: &Path) -> PathBuf {
    fs::create_dir_all(bin).expect("bin");
    let copied = bin.join("fresh-prove");
    fs::copy(source, &copied).expect("copy");
    let mut perms = fs::metadata(&copied).expect("meta").permissions();
    perms.set_mode(perms.mode() | 0o755);
    fs::set_permissions(&copied, perms).expect("mode");
    copied
}

fn plant(prefix: &Path) -> String {
    plant_under(&prefix.join("registry"))
}

fn plant_under(registry: &Path) -> String {
    let index = "index.crates.io-test";
    let dir_name = format!("{}-{}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    let extract = registry.join("src").join(index).join(&dir_name);
    fs::create_dir_all(extract.join("src")).expect("extract");
    fs::create_dir_all(registry.join("cache").join(index)).expect("cache");
    let manifest = format!(
        "[package]\nname = \"{}\"\nversion = \"{}\"\n\n[dependencies]\nfoo = {{ version = \"9.9.9\" }}\n",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    );
    let body = b"pub fn marker() {}\n";
    fs::write(extract.join("Cargo.toml"), &manifest).expect("manifest");
    fs::write(extract.join("src/lib.rs"), body).expect("source");
    let archive = crate::release::crate_pack::gzip_tar(
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION"),
        &[("Cargo.toml", manifest.as_bytes()), ("src/lib.rs", body)],
    );
    let digest = sha256(&archive);
    let files = format!(
        "{{\"files\":{{\"Cargo.toml\":\"{}\",\"src/lib.rs\":\"{}\"}},\"package\":\"{digest}\"}}",
        sha256(manifest.as_bytes()),
        sha256(body)
    );
    fs::write(extract.join(".cargo-checksum.json"), files).expect("checksum");
    fs::write(
        registry
            .join("cache")
            .join(index)
            .join(format!("{dir_name}.crate")),
        archive,
    )
    .expect("crate");
    digest
}

fn extract(prefix: &Path, version: &str) -> PathBuf {
    prefix
        .join("registry/src/index.crates.io-test")
        .join(format!("{}-{}", env!("CARGO_PKG_NAME"), version))
}

fn write_version_binding(root: &Path, version: &str, cksum: &str) {
    let body = format!(
        "registry crates.io\nname {}\nversion {version}\ncksum {cksum}\n",
        env!("CARGO_PKG_NAME")
    );
    fs::write(root.join("registry-binding"), body).expect("plant");
}

fn write_planted_binding(root: &Path, cksum: &str) {
    let body = format!(
        "registry crates.io\nname {}\nversion {}\ncksum {cksum}\n",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    );
    fs::write(root.join("registry-binding"), body).expect("plant");
}

fn write_cache(prefix: &Path, digest: &str) {
    let path = prefix.join("registry/index/index.crates.io-test/.cache/si/m-/sim-lib-world");
    fs::create_dir_all(path.parent().expect("cache parent")).expect("cache dir");
    let mut bytes = b"\x03\x02\x00\x00\x00etag: \"unit\"\0".to_vec();
    bytes.extend(env!("CARGO_PKG_VERSION").as_bytes());
    bytes.push(0);
    let json = format!(
        "{{\"name\":\"{}\",\"vers\":\"{}\",\"cksum\":\"{digest}\"}}",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    );
    bytes.extend(json.as_bytes());
    bytes.push(0);
    fs::write(path, bytes).expect("cache row");
}

fn fetch_published_crate(fixture: &crate::completion::PublishedFixture<'_>) -> Vec<u8> {
    let name = env!("CARGO_PKG_NAME");
    let version = fixture.version;
    let url = format!("https://static.crates.io/crates/{name}/{name}-{version}.crate");
    let agent = ureq::AgentBuilder::new()
        .https_only(true)
        .redirects(0)
        .timeout(std::time::Duration::from_secs(60))
        .timeout_connect(std::time::Duration::from_secs(10))
        .try_proxy_from_env(false)
        .user_agent("sim-lib-world")
        .build();
    let response = agent
        .get(&url)
        .call()
        .unwrap_or_else(|error| panic!("download {name} {version}: {error}"));
    assert_eq!(response.status(), 200);
    let mut body = Vec::new();
    response
        .into_reader()
        .take((32 * 1024 * 1024) + 1)
        .read_to_end(&mut body)
        .expect("crate body");
    assert!(body.len() <= 32 * 1024 * 1024, "crate bound");
    assert_eq!(
        sha256(&body),
        fixture.checksum,
        "registry archive checksum for {name} {version}"
    );
    body
}

fn plant_published(registry: &Path, version: &str, archive: &[u8]) -> String {
    let name = env!("CARGO_PKG_NAME");
    let members = crate::release::archive_members(archive, name, version).expect("members");
    assert!(!members.is_empty());
    let index = "index.crates.io-test";
    let dir_name = format!("{name}-{version}");
    let extract = registry.join("src").join(index).join(&dir_name);
    // Derive the expected source from the fetched archive before the
    // installed caller opens the fixture or observes a registry binding.
    let mut source = Sha256::new();
    source.update(b"sim-world-package-source-v1\0");
    for (rel, bytes) in &members {
        source.update((rel.len() as u64).to_be_bytes());
        source.update(rel.as_bytes());
        source.update((bytes.len() as u64).to_be_bytes());
        source.update(bytes);
        assert!(
            !rel.contains('"') && !rel.contains('\\'),
            "member path {rel}"
        );
        let path = extract.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, bytes).expect("member");
    }
    let mut files = String::from("{\"files\":{");
    for (index, (rel, bytes)) in members.iter().enumerate() {
        if index > 0 {
            files.push(',');
        }
        files.push('"');
        files.push_str(rel);
        files.push_str("\":\"");
        files.push_str(&sha256(bytes));
        files.push('"');
    }
    files.push_str("},\"package\":\"");
    files.push_str(&sha256(archive));
    files.push_str("\"}");
    fs::write(extract.join(".cargo-checksum.json"), files).expect("checksum");
    let cache = registry.join("cache").join(index);
    fs::create_dir_all(&cache).expect("cache");
    fs::write(cache.join(format!("{dir_name}.crate")), archive).expect("crate");
    format!("{:x}", source.finalize())
}

fn release_line(datum: &sim_kernel::Datum) -> String {
    let sim_kernel::Datum::Node { tag, fields } = datum else {
        return "not-a-node".to_owned();
    };
    let observed = fields
        .iter()
        .find_map(|(symbol, value)| {
            if symbol.as_qualified_str() != "observed-sha256" {
                return None;
            }
            let sim_kernel::Datum::String(text) = value else {
                return None;
            };
            Some(text.clone())
        })
        .unwrap_or_default();
    format!("{} {observed}", tag.as_qualified_str())
}

fn sha256(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}
