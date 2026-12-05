// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

#[test]
fn a_relative_checkout_name_lands() {
    let repo = super::repo("relative");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    fs::create_dir(repo.join("generated")).unwrap();
    super::write(&repo, "generated/out.txt", b"gen\n");
    let parent = repo.parent().unwrap().to_path_buf();
    let _cwd = Cwd::enter(&parent);
    let landed = super::land(Path::new("checkout"));
    assert_eq!(super::text(&landed, "reason"), "landed");
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(
        fs::read(parent.join("checkout/src/a.txt")).unwrap(),
        b"A\nb\nC\n"
    );
    super::retire(&repo);
}

#[test]
fn the_provision_command_seals_one_new_parent() {
    let parent = fresh_parent("provision");
    let root = parent.join("checkout");
    let created = provision(&root);
    assert_eq!(super::text(&created, "reason"), "provisioned");
    assert_eq!(super::number(&created, "writes"), 0);
    assert!(root.is_dir());
    assert!(parent.join(".checkout.sim-land.seal").is_file());
    assert!(parent.join(".checkout.sim-land.lock").is_file());
    let again = provision(&root);
    assert_eq!(super::text(&again, "reason"), "custody-refused");
    assert_eq!(super::number(&again, "writes"), 0);
    assert!(parent.join(".checkout.sim-land.seal").is_file());
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn an_existing_parent_is_refused_and_its_names_stay() {
    let parent = fresh_parent("existing");
    fs::create_dir_all(&parent).unwrap();
    fs::write(parent.join("sentinel"), b"keep\n").unwrap();
    let root = parent.join("checkout");
    let before = names(&parent);
    let refused = provision(&root);
    assert_eq!(super::text(&refused, "reason"), "custody-refused");
    assert_eq!(super::number(&refused, "writes"), 0);
    assert_eq!(fs::read(parent.join("sentinel")).unwrap(), b"keep\n");
    assert_eq!(names(&parent), before);
    assert!(!root.exists());
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn a_seal_naming_another_owner_is_refused() {
    let repo = super::repo("other-owner");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let parent = repo.parent().unwrap();
    let seal = parent.join(".checkout.sim-land.seal");
    let recorded = fs::read_to_string(&seal).unwrap();
    let mut fields: Vec<String> = recorded
        .trim_end_matches('\n')
        .split(' ')
        .map(str::to_owned)
        .collect();
    let owner: u32 = fields.pop().unwrap().parse().unwrap();
    fields.push(owner.wrapping_add(1).to_string());
    let mut forged = fields.join(" ");
    forged.push('\n');
    fs::write(&seal, &forged).unwrap();
    let parent_names = names(parent);
    let parent_mode = mode(parent);
    let file_mode = mode(&repo.join("src/a.txt"));
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(names(parent), parent_names);
    assert_eq!(mode(parent), parent_mode);
    assert_eq!(mode(&repo.join("src/a.txt")), file_mode);
    assert_eq!(fs::read_to_string(&seal).unwrap(), forged);
    super::retire(&repo);
}

struct Cwd(PathBuf);

impl Cwd {
    fn enter(path: &Path) -> Self {
        let old = std::env::current_dir().unwrap();
        std::env::set_current_dir(path).unwrap();
        Self(old)
    }
}

impl Drop for Cwd {
    fn drop(&mut self) {
        let _ = std::env::set_current_dir(&self.0);
    }
}

struct ClearHook;

impl Drop for ClearHook {
    fn drop(&mut self) {
        super::super::fd::clear_interval();
    }
}

fn hold_open_window(root: &Path) {
    let _ = root;
    let Ok(text) = std::env::var("LAND_CHECKOUT_HOLD_SECS") else {
        return;
    };
    let Ok(secs) = text.parse::<u64>() else {
        return;
    };
    std::thread::sleep(std::time::Duration::from_secs(secs));
}

/// Runs one `sim land checkout` dispatch for `LAND_CHECKOUT_ROOT`.
#[test]
#[ignore = "one process invocation of sim land checkout"]
fn one_cli_land() {
    let root = std::env::var("LAND_CHECKOUT_ROOT").expect("LAND_CHECKOUT_ROOT");
    let _clear = ClearHook;
    super::super::fd::arm_interval(super::super::fd::Interval::BeforeRevise, hold_open_window);
    let datum = super::land(Path::new(&root));
    println!("REASON={}", super::text(&datum, "reason"));
    println!("WRITES={}", super::number(&datum, "writes"));
}

fn provision(root: &Path) -> sim_kernel::Datum {
    super::dispatch(&["sim", "land", "provision", &root.display().to_string()])
}

fn fresh_parent(name: &str) -> PathBuf {
    let id = super::NEXT.fetch_add(1, Ordering::Relaxed);
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/lc07-{name}-{id}"))
}

fn names(dir: &Path) -> Vec<String> {
    let mut found = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    found.sort();
    found
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode()
}
