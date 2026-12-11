// SPDX-License-Identifier: MPL-2.0
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs::File;
use std::io::Read;

use rustix::fs::{Mode, OFlags, openat};

pub(super) fn probe_exist_four() -> bool {
    use std::sync::atomic::{AtomicU8, Ordering};
    static LEFT: AtomicU8 = AtomicU8::new(4);
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_EXIST_FOUR").is_none() {
        return false;
    }
    let left = LEFT.load(Ordering::Relaxed);
    if left == 0 {
        return false;
    }
    LEFT.store(left - 1, Ordering::Relaxed);
    true
}

pub(super) fn probe_exist_exhausted() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_EXIST_EXHAUST").is_some()
}

pub(super) fn probe_exist_once() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_PROBE_EXIST").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

pub(super) fn refuse_replace(bytes: &str) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static OPEN: AtomicBool = AtomicBool::new(false);
    static DONE: AtomicBool = AtomicBool::new(false);
    let (flag, armed) = if bytes.starts_with("open ") {
        (
            &OPEN,
            std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_REPLACE_OPEN").is_some(),
        )
    } else if bytes.starts_with("done ") {
        (
            &DONE,
            std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_REPLACE_DONE").is_some(),
        )
    } else {
        return false;
    };
    armed && !flag.swap(true, Ordering::Relaxed)
}

pub(super) fn open_write_zero_once(bytes: &str) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    bytes.starts_with("open ")
        && std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE_ZERO").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

pub(super) fn fail_read_once() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_READ_ONCE").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

pub(super) fn plant_pid_probes(dir: &File, name: &str) {
    if std::env::var_os("SIM_WORLD_NATIVE_PLANT_PID_PROBES").is_none() {
        return;
    }
    let pid = std::process::id();
    for n in 0..32 {
        let probe = format!("{name}.link-probe-{pid}-{n}");
        let _ = openat(
            dir,
            probe.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::from_raw_mode(0o600),
        );
    }
}

pub(super) fn fail_probe_entropy() -> bool {
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_PROBE_ENTROPY").is_some()
}

pub(super) fn plant_repeated_mark(dir: &File, name: &str) {
    if std::env::var_os("SIM_WORLD_NATIVE_PLANT_REPEATED_MARK").is_none() {
        return;
    }
    let probe = format!("{name}.link-probe-x1-0");
    let _ = openat(
        dir,
        probe.as_str(),
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    );
}

pub(super) fn fail_write_sync_once() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_WRITE_SYNC_ONCE").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

pub(super) fn fail_hold_release() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_RELEASE").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

pub(super) fn fail_hold_id_read() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_HOLD_ID_READ").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

pub(super) fn fail_pin_before_done() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ONCE: AtomicBool = AtomicBool::new(false);
    std::env::var_os("SIM_WORLD_NATIVE_FAIL_PIN_BEFORE_DONE").is_some()
        && !ONCE.swap(true, Ordering::Relaxed)
}

// A readable done is reported as an IO failure, so close_repair
// classifies the relinked name as unreadable.
pub(super) fn fail_visible_done(dir: &File, name: &str) -> bool {
    if std::env::var_os("SIM_WORLD_NATIVE_FAIL_HELD_DONE_READ").is_none() {
        return false;
    }
    let Ok(fd) = openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    ) else {
        return false;
    };
    let mut bytes = [0_u8; 5];
    File::from(fd).read(&mut bytes).ok() == Some(5) && &bytes == b"done "
}
