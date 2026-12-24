use sim_kernel::Datum;

use super::observe_for;

#[test]
fn every_gap_must_be_strictly_below_five_seconds() {
    let limit = super::LIMIT_NS;
    assert!(super::healthy_intervals(&[1, 2, 3]));
    assert!(super::healthy_intervals(&[limit - 1, limit - 1, limit - 1]));
    // A gap at the ceiling is silence, not a heartbeat.
    assert!(!super::healthy_intervals(&[1, 2, limit]));
    assert!(!super::healthy_intervals(&[limit, 1, 2]));
    assert!(!super::healthy_intervals(&[1, 2, limit + 1]));
    assert!(!super::healthy_intervals(&[1, 2]));
    assert!(!super::healthy_intervals(&[]));
}

#[test]
fn delaying_only_the_release_past_five_seconds_refuses_the_trace() {
    let limit = super::LIMIT_NS;
    let healthy = super::classify("release-healthy", &[1, 2, limit - 1]).expect("healthy");
    assert!(healthy.holds());
    let delayed = super::classify("release-delayed", &[1, 2, limit + 1]);
    let error = delayed.expect_err("release-only delay was accepted");
    assert!(error.to_string().contains("cleanup-silence"), "{error}");
    let at_limit = super::classify("release-at-limit", &[1, 2, limit]);
    assert!(at_limit.is_err());
}

#[test]
fn a_hold_paused_past_five_seconds_is_refused_at_the_owner() {
    let occurrence = format!("paused-hold-{}", std::process::id());
    super::with_native_dir(|| {
        let held =
            super::observe_hold(&occurrence, std::time::Duration::ZERO).expect("zero-pause hold");
        assert!(held.holds());
        let paused = super::observe_hold(&occurrence, std::time::Duration::from_secs(6));
        let error = paused.expect_err("six-second pause was accepted");
        assert!(error.to_string().contains("cleanup-silence"), "{error}");
    });
}

#[test]
fn cleanup_measures_the_native_store_directory() {
    let home = std::path::Path::new("/home/operator");
    let fallback =
        crate::converge::native_store::directory_from(None, Some(home.as_os_str()), false);
    let mut expected = std::path::PathBuf::from(home);
    expected.extend([".local", "state", "sim", "world-native"]);
    assert_eq!(fallback.as_deref(), Some(expected.as_path()));
    assert!(
        crate::converge::native_store::directory_from(None, Some(home.as_os_str()), true).is_none()
    );
    let explicit = std::path::Path::new("/srv/sim/world-native");
    assert_eq!(
        crate::converge::native_store::directory_from(
            Some(explicit.as_os_str()),
            Some(home.as_os_str()),
            false,
        )
        .as_deref(),
        Some(explicit)
    );
    let missing = observe_for("world-final").expect_err("memory store measured a flock");
    assert!(
        missing.to_string().contains("native flock was not held"),
        "{missing}"
    );
}

#[test]
fn native_flock_missing_directory_leaves_support_9_open() {
    let missing = super::without_native_dir(|| observe_for("world-final"));
    let modeled = crate::cleanup_beats::measure_held_intervals(std::time::Duration::ZERO);
    let error = missing.expect_err("missing directory cleared support 9");
    assert!(
        error.to_string().contains("native flock was not held"),
        "{error}"
    );
    assert!(modeled.is_ok(), "modeled session ask failed: {modeled:?}");
}

#[test]
fn measure_hold_uses_the_shipped_command() {
    let command = crate::WorldCommandLib::new().expect("command");
    let argv = ["sim".to_owned(), "measure".to_owned(), "hold".to_owned()];
    let missing = super::without_native_dir(|| crate::command::dispatch_argv(&command, &argv));
    let error = missing.expect_err("a hidden native directory returned a hold");
    assert!(error.contains("native flock was not held"), "{error}");
    let measured = super::with_native_dir(|| {
        crate::command::dispatch_argv(&command, &argv).expect("hold dispatch")
    });
    let Datum::Node { tag, fields } = &measured else {
        panic!("hold record is not a node: {measured:?}");
    };
    assert_eq!(tag.as_qualified_str(), "world/hold-measure-v1");
    assert_eq!(text(fields, "command"), "hold");
    assert_eq!(text(fields, "occurrence"), "measure-hold");
    let intervals = numbers(fields, "intervals-ns");
    assert!(intervals.len() >= 3, "flock hold recorded too few gaps");
    let ceiling = count(fields, "ceiling-ns");
    assert_eq!(ceiling, 5_000_000_000);
    assert!(intervals.iter().all(|gap| *gap < ceiling));
    let max_ns = intervals.iter().copied().max().unwrap_or(0);
    assert_eq!(count(fields, "max-ns"), max_ns);
    assert_eq!(
        count(fields, "samples"),
        u64::try_from(intervals.len()).unwrap()
    );
    assert!(flag(fields, "within"));
    assert_eq!(count(fields, "effects"), 0);
    assert_eq!(count(fields, "subprocesses"), 0);
    assert!(flag(fields, "resident"));
    eprintln!("hold-max-ns {max_ns}");
    let named_argv = [
        "sim".to_owned(),
        "measure".to_owned(),
        "hold".to_owned(),
        "selected-occurrence".to_owned(),
    ];
    let named = super::with_native_dir(|| {
        crate::command::dispatch_argv(&command, &named_argv).expect("named hold")
    });
    let Datum::Node { tag, fields } = &named else {
        panic!("named hold record is not a node: {named:?}");
    };
    assert_eq!(tag.as_qualified_str(), "world/hold-measure-v1");
    assert_eq!(text(fields, "occurrence"), "selected-occurrence");
}

#[test]
fn the_measuring_process_keeps_the_hold() {
    let occurrence = format!("same-process-{}", std::process::id());
    let command = crate::WorldCommandLib::new().expect("command");
    let argv = [
        "sim".to_owned(),
        "measure".to_owned(),
        "hold".to_owned(),
        occurrence.clone(),
    ];
    super::with_native_dir(|| {
        crate::command::dispatch_argv(&command, &argv).expect("hold");
        let live = super::cleanup_for(&occurrence).expect("measured hold");
        assert!(live.holds(), "the measuring process dropped the hold");
        let reopened = super::reopen_recorded(&occurrence).expect("retained file");
        assert!(!reopened.holds(), "a reopened file measured the hold");
    });
}

#[test]
fn a_rewritten_valid_bond_does_not_reuse_the_live_hold() {
    let occurrence = format!("rewrite-bond-{}", std::process::id());
    super::with_native_dir(|| {
        let live = super::observe_for(&occurrence).expect("hold");
        assert!(
            super::cleanup_for(&occurrence).is_some_and(|trace| trace.holds()),
            "the measuring process dropped the hold"
        );
        let root = super::native_root().expect("native dir");
        let path = root.join("cleanup-hold").join(&occurrence);
        let text = std::fs::read_to_string(&path).expect("hold file");
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        let count: usize = lines[2].parse().expect("count");
        let original: u128 = lines[3].parse().expect("gap");
        let replacement = if original == 1 { 2 } else { 1 };
        assert_ne!(replacement, original);
        assert!(replacement < super::NativeCleanup::silence_ceiling_ns());
        lines[3] = replacement.to_string();
        let intervals: Vec<u128> = lines[3..3 + count]
            .iter()
            .map(|line| line.parse().expect("interval"))
            .collect();
        let bond_line = lines[3 + count].clone();
        let mut parts = bond_line.split(' ');
        assert_eq!(parts.next(), Some("bond"));
        let n: u64 = parts.next().expect("bond n").parse().expect("bond n");
        let mac = super::Bond::mac_for(n, &live.body(), &intervals);
        let mac_hex: String = mac.iter().map(|byte| format!("{byte:02x}")).collect();
        lines[3 + count] = format!("bond {n} {mac_hex}");
        let mut rewritten = lines.join("\n");
        rewritten.push('\n');
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
            .expect("rewrite");
        file.write_all(rewritten.as_bytes()).expect("write");
        file.sync_all().expect("sync");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("mode");
        assert!(
            super::cleanup_for(&occurrence).is_none(),
            "a rewritten bond reused the live hold"
        );
    });
}

#[test]
fn a_hold_stays_with_the_store_that_measured_it() {
    let occurrence = format!("store-switch-{}", std::process::id());
    super::with_native_dir(|| {
        super::observe_for(&occurrence).expect("hold");
        assert!(
            super::cleanup_for(&occurrence).is_some_and(|trace| trace.holds()),
            "the measuring store dropped the hold"
        );
        super::with_native_dir(|| {
            assert!(
                super::cleanup_for(&occurrence).is_none(),
                "another store returned this occurrence's hold"
            );
        });
        assert!(
            super::cleanup_for(&occurrence).is_some_and(|trace| trace.holds()),
            "returning to the measuring store lost the hold"
        );
    });
}

fn text<'a>(fields: &'a [(sim_kernel::Symbol, sim_kernel::Datum)], name: &str) -> &'a str {
    let sim_kernel::Datum::String(value) = field(fields, name) else {
        panic!("{name} is not text");
    };
    value
}

fn count(fields: &[(sim_kernel::Symbol, sim_kernel::Datum)], name: &str) -> u64 {
    let sim_kernel::Datum::Number(value) = field(fields, name) else {
        panic!("{name} is not a number");
    };
    value.canonical.parse().expect(name)
}

fn flag(fields: &[(sim_kernel::Symbol, sim_kernel::Datum)], name: &str) -> bool {
    let sim_kernel::Datum::Bool(value) = field(fields, name) else {
        panic!("{name} is not a bool");
    };
    *value
}

fn numbers(fields: &[(sim_kernel::Symbol, sim_kernel::Datum)], name: &str) -> Vec<u64> {
    let sim_kernel::Datum::Vector(values) = field(fields, name) else {
        panic!("{name} is not a vector");
    };
    values
        .iter()
        .map(|value| {
            let sim_kernel::Datum::Number(number) = value else {
                panic!("{name} item is not a number");
            };
            number.canonical.parse().expect(name)
        })
        .collect()
}

fn field<'a>(
    fields: &'a [(sim_kernel::Symbol, sim_kernel::Datum)],
    name: &str,
) -> &'a sim_kernel::Datum {
    fields
        .iter()
        .find(|(symbol, _)| symbol.as_qualified_str() == name)
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("missing {name}"))
}

#[test]
fn native_flock_short_hold_binds_the_selected_occurrence() {
    let cleanup = super::with_native_dir(|| observe_for("world-final").expect("short flock hold"));
    assert!(cleanup.holds());
    assert!(cleanup.bound_to("world-final"));
    assert!(!cleanup.bound_to("other-occurrence"));
}
