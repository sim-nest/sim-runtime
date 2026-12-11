// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::RefCell;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::thread;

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
    let owner: u32 = fields[7].parse().unwrap();
    fields[7] = owner.wrapping_add(1).to_string();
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

#[test]
fn a_previously_shared_file_is_refused_and_its_bytes_stay() {
    let parent = fresh_parent("shared-old");
    let root = parent.join("checkout");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(root.join("src/a.txt"), b"A\nb\nc\n").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let lock = parent.join(".checkout.sim-land.lock");
    let seal = parent.join(".checkout.sim-land.seal");
    fs::write(&lock, b"0123456789abcdef0123456789abcdef").unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&seal, b"v2 placeholder\n").unwrap();
    fs::set_permissions(&seal, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&seal, seal_text(&parent, &root, &lock)).unwrap();
    let landed = super::land(&root);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(root.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    fs::remove_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/a.txt"), b"A\nb\nc\n").unwrap();
    let admitted = super::land(&root);
    assert_ne!(super::text(&admitted, "reason"), "custody-refused");
    assert_eq!(fs::read(root.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn a_directory_born_before_its_seal_is_refused() {
    let parent = fresh_parent("old-dir");
    let root = parent.join("checkout");
    fs::create_dir_all(&root).unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(10));
    let lock = parent.join(".checkout.sim-land.lock");
    let seal = parent.join(".checkout.sim-land.seal");
    fs::write(&lock, b"0123456789abcdef0123456789abcdef").unwrap();
    fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
    fs::write(&seal, b"v2 placeholder\n").unwrap();
    fs::set_permissions(&seal, fs::Permissions::from_mode(0o600)).unwrap();
    let sealed = seal_text(&parent, &root, &lock);
    fs::write(&seal, &sealed).unwrap();
    let landed = super::land(&root);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert!(root.is_dir());
    assert_eq!(fs::read(&seal).unwrap(), sealed.into_bytes());
    let _ = fs::remove_dir_all(&parent);
}

#[test]
fn an_ancestor_opened_before_the_write_is_refused() {
    let (hold, repo) = sealed_repo("late-ancestor");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _clear = ClearHook;
    let file = repo.join("src/a.txt");
    let before = fs::symlink_metadata(&file).unwrap();
    super::super::fd::arm_interval(super::super::fd::Interval::BeforeOverwrite, open_hold);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    let after = fs::symlink_metadata(&file).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"A\nb\nc\n");
    assert_eq!(after.mode(), before.mode());
    assert_eq!(after.mtime(), before.mtime());
    assert_eq!(after.mtime_nsec(), before.mtime_nsec());
    assert_eq!(after.ctime(), before.ctime());
    assert_eq!(after.ctime_nsec(), before.ctime_nsec());
    assert_eq!(after.ino(), before.ino());
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let _ = fs::remove_dir_all(&hold);
}

fn open_hold(root: &Path) {
    let hold = root.parent().unwrap().parent().unwrap();
    fs::set_permissions(hold, fs::Permissions::from_mode(0o777)).unwrap();
}

#[test]
fn a_closed_edit_before_the_lease_is_left_in_place() {
    let repo = super::repo("closed-edit");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _clear = ClearHook;
    super::super::fd::arm_interval(super::super::fd::Interval::BeforeOverwrite, replace_closed);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"edited\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    super::retire(&repo);
}

fn replace_closed(root: &Path) {
    fs::write(root.join("src/a.txt"), b"edited\n").unwrap();
}

/// A pause after the lease check extends the observed inode. Publication
/// sees those bytes on the admitted descriptor and creates no name.
#[test]
fn a_pause_after_the_lease_check_does_not_truncate_the_other_inode() {
    let repo = super::repo("pause-publish");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let file = repo.join("src/a.txt");
    let before = fs::symlink_metadata(&file).unwrap();
    let _clear = ClearHook;
    super::super::fd::arm_interval(super::super::fd::Interval::BeforePublish, pause_and_extend);
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    let extended = b"A\nb\nc\nTHEIRS-IS-LONGER\n";
    assert_eq!(fs::read(&file).unwrap(), extended);
    let after = fs::symlink_metadata(&file).unwrap();
    assert_eq!(after.ino(), before.ino());
    let mut held = PAUSED
        .with(|slot| slot.borrow_mut().take())
        .expect("held writer");
    held.seek(SeekFrom::Start(0)).unwrap();
    let mut held_bytes = Vec::new();
    held.read_to_end(&mut held_bytes).unwrap();
    assert_eq!(held_bytes, extended);
    assert_eq!(held.metadata().unwrap().ino(), before.ino());
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    let names = names(&repo.join("src"));
    assert!(names.iter().all(|name| !name.starts_with(".land-")));
    drop(held);
    super::retire(&repo);
}

#[test]
fn publication_keeps_a_private_mode() {
    publication_preserves_mode("mode-private", 0o600);
}

#[test]
fn publication_keeps_an_executable_mode() {
    publication_preserves_mode("mode-exec", 0o700);
}

#[test]
fn publication_keeps_a_set_user_id_mode() {
    publication_preserves_mode("mode-setuid", 0o4644);
}

fn publication_preserves_mode(label: &str, bits: u32) {
    let repo = super::repo(label);
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let file = repo.join("src/a.txt");
    fs::set_permissions(&file, fs::Permissions::from_mode(bits)).unwrap();
    let before = fs::symlink_metadata(&file).unwrap();
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "landed", "{label}");
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(fs::read(&file).unwrap(), b"A\nb\nC\n");
    let after = fs::symlink_metadata(&file).unwrap();
    assert_ne!(after.ino(), before.ino());
    assert_eq!(after.mode() & 0o7777, bits);
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    super::retire(&repo);
}

#[test]
fn an_already_landed_file_rechecks_unrelated_bytes() {
    let repo = super::repo("stale-dirt-lease");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _clear = ClearHook;
    super::super::fd::arm_interval(
        super::super::fd::Interval::BeforeOverwrite,
        install_postimage_and_dirt,
    );
    let landed = super::land(&repo);
    assert_eq!(super::tag(&landed), "world/land-checkout-gap-v1");
    assert_eq!(super::text(&landed, "reason"), "bound");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"changed\n");
    super::retire(&repo);
}

#[test]
fn a_transient_private_peek_is_not_the_leased_decision() {
    let repo = super::repo("transient-private");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let _clear = ClearHook;
    super::super::fd::arm_interval(
        super::super::fd::Interval::BeforeRevise,
        plant_private_then_restore,
    );
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "landed");
    assert_eq!(super::number(&landed, "writes"), 1);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nC\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    super::retire(&repo);
}

fn install_postimage_and_dirt(root: &Path) {
    fs::write(root.join("src/a.txt"), b"A\nb\nC\n").unwrap();
    fs::write(root.join("dirt.txt"), b"changed\n").unwrap();
}

fn plant_private_then_restore(root: &Path) {
    fs::write(root.join("src/a.txt"), b"private-material:swap\n").unwrap();
    super::super::fd::arm_interval(super::super::fd::Interval::BeforeOverwrite, restore_foreign);
}

fn restore_foreign(root: &Path) {
    fs::write(root.join("src/a.txt"), b"A\nb\nc\n").unwrap();
}

thread_local! {
    static PAUSED: RefCell<Option<File>> = const { RefCell::new(None) };
}

fn pause_and_extend(root: &Path) {
    assert!(unnamed_inode_holds(b"A\nb\nC\n"));
    unlock_target_lease(root);
    let mut file = fs::OpenOptions::new()
        .read(true)
        .append(true)
        .open(root.join("src/a.txt"))
        .unwrap();
    file.write_all(b"THEIRS-IS-LONGER\n").unwrap();
    PAUSED.with(|slot| *slot.borrow_mut() = Some(file));
}

#[allow(unsafe_code)]
fn unnamed_inode_holds(bytes: &[u8]) -> bool {
    let Ok(entries) = fs::read_dir("/proc/self/fd") else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(fd) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        // SAFETY: `fd` is a descriptor this process already holds. `fstat`
        // and `pread` do not use a caller-supplied pointer except the
        // stack buffer.
        let matched = unsafe {
            let mut stat = std::mem::zeroed();
            if nix::libc::fstat(fd, &mut stat) != 0 || stat.st_nlink != 0 {
                false
            } else {
                let mut got = vec![0_u8; bytes.len()];
                let n = nix::libc::pread(fd, got.as_mut_ptr().cast(), got.len(), 0);
                n == isize::try_from(bytes.len()).unwrap_or(-1) && got == bytes
            }
        };
        if matched {
            return true;
        }
    }
    false
}

#[allow(unsafe_code)]
fn unlock_target_lease(root: &Path) {
    let target = root.join("src/a.txt");
    let meta = fs::symlink_metadata(&target).unwrap();
    let want_dev = meta.dev();
    let want_ino = meta.ino();
    let entries = fs::read_dir("/proc/self/fd").unwrap();
    for entry in entries.flatten() {
        let Ok(fd) = entry.file_name().to_string_lossy().parse::<i32>() else {
            continue;
        };
        // SAFETY: `fd` is a descriptor this process already holds. `fstat`
        // and `F_SETLEASE` do not take a pointer from the caller.
        let matched = unsafe {
            let mut stat = std::mem::zeroed();
            nix::libc::fstat(fd, &mut stat) == 0
                && stat.st_dev == want_dev
                && stat.st_ino == want_ino
        };
        if matched {
            unsafe {
                let _ = nix::libc::fcntl(fd, nix::libc::F_SETLEASE, nix::libc::F_UNLCK);
            }
        }
    }
}

#[test]
fn a_rollback_with_another_descriptor_writes_nothing() {
    let repo = super::repo("rollback-open");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "rollback", b"1\n");
    let file = repo.join("src/a.txt");
    let before = fs::symlink_metadata(&file).unwrap();
    let (ready_tx, ready_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let held = file.clone();
    let handle = thread::spawn(move || {
        let extra = File::options().read(true).write(true).open(&held).unwrap();
        ready_tx.send(()).unwrap();
        let _ = release_rx.recv();
        drop(extra);
    });
    ready_rx.recv().unwrap();
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "custody-refused");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(&file).unwrap(), b"A\nb\nc\n");
    let after = fs::symlink_metadata(&file).unwrap();
    assert_eq!(after.mode(), before.mode());
    assert_eq!(after.mtime(), before.mtime());
    assert_eq!(after.mtime_nsec(), before.mtime_nsec());
    assert_eq!(after.ctime(), before.ctime());
    assert_eq!(after.ctime_nsec(), before.ctime_nsec());
    assert_eq!(after.ino(), before.ino());
    release_tx.send(()).unwrap();
    handle.join().unwrap();
    super::retire(&repo);
}

fn sealed_repo(name: &str) -> (PathBuf, PathBuf) {
    let hold = fresh_parent(name);
    fs::create_dir_all(&hold).unwrap();
    fs::set_permissions(&hold, fs::Permissions::from_mode(0o700)).unwrap();
    let root = hold.join("nest").join("checkout");
    let created = provision(&root);
    assert_eq!(super::text(&created, "reason"), "provisioned");
    fs::create_dir_all(root.join("src")).unwrap();
    super::git(&root, &["init", "-b", "main"]);
    super::git(&root, &["config", "user.email", "bo@idipsum.se"]);
    super::git(&root, &["config", "user.name", "Bo Herlin"]);
    super::write(&root, "src/a.txt", b"a\nb\nc\n");
    super::git(&root, &["add", "src/a.txt"]);
    super::git(&root, &["commit", "-m", "base"]);
    (hold, root)
}

#[test]
fn a_hard_linked_dirt_file_is_not_rewritten() {
    let repo = super::repo("dirt-link");
    super::write(&repo, "src/a.txt", b"A\nb\nc\n");
    super::write(&repo, "dirt.txt", b"keep\n");
    let outside = super::beside(&repo, "dirt-out");
    fs::hard_link(repo.join("dirt.txt"), &outside).unwrap();
    let landed = super::land(&repo);
    assert_eq!(super::text(&landed, "reason"), "hardlink-escape");
    assert_eq!(super::number(&landed, "writes"), 0);
    assert_eq!(fs::read(repo.join("src/a.txt")).unwrap(), b"A\nb\nc\n");
    assert_eq!(fs::read(repo.join("dirt.txt")).unwrap(), b"keep\n");
    assert_eq!(fs::read(&outside).unwrap(), b"keep\n");
    let _ = fs::remove_file(&outside);
    super::retire(&repo);
}

#[test]
fn a_world_writable_ancestor_is_refused() {
    let open = fresh_parent("open-ancestor");
    fs::create_dir_all(&open).unwrap();
    fs::set_permissions(&open, fs::Permissions::from_mode(0o777)).unwrap();
    let root = open.join("parent").join("checkout");
    let refused = provision(&root);
    assert_eq!(super::text(&refused, "reason"), "custody-refused");
    assert_eq!(super::number(&refused, "writes"), 0);
    assert!(!open.join("parent").exists());
    let _ = fs::remove_dir_all(&open);
}

fn seal_text(parent: &Path, root: &Path, lock: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    let parent_meta = fs::symlink_metadata(parent).unwrap();
    let root_meta = fs::symlink_metadata(root).unwrap();
    let parent_birth = birth_of(parent);
    let root_birth = birth_of(root);
    let lock_bytes = fs::read(lock).unwrap();
    let witness = {
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(&lock_bytes);
        digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    format!(
        "v2 {} {} {} {} {} {} {} {} {} {} {} {witness}\n",
        parent_meta.dev(),
        parent_meta.ino(),
        parent_meta.ctime(),
        parent_meta.ctime_nsec(),
        root_meta.dev(),
        root_meta.ino(),
        parent_meta.uid(),
        parent_birth.0,
        parent_birth.1,
        root_birth.0,
        root_birth.1
    )
}

fn birth_of(path: &Path) -> (i64, u32) {
    let stat = rustix::fs::statx(
        rustix::fs::CWD,
        path,
        rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
        rustix::fs::StatxFlags::BTIME,
    )
    .unwrap();
    (stat.stx_btime.tv_sec, stat.stx_btime.tv_nsec)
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
    let parent =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/lc07-{name}-{id}"));
    // Overwrite keeps birth time, so a leftover directory is not a fresh tree.
    let _ = fs::remove_dir_all(&parent);
    parent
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
