//! Concurrency, resource-locking, barrier ordering, batch chunking, glob skipping, and
//! single-pass git snapshot integration tests for [`unsloppy_engine::runner::StepScheduler`].

use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex};

use unsloppy_engine::pack::{HunkFilter, ScanScope};
use unsloppy_engine::runner::{
    CheckOptions, FileGlobFilter, ScheduledStep, StepOutcome, StepScheduler,
    merge_and_dedup_findings, partition_file_batches, run_check,
};
use unsloppy_scan::git_snapshot::{GitDiffMode, GitSnapshot};
use unsloppy_schema::types::{Finding, Lang, Layer, Severity};

fn sample_finding(rule_id: &str, file: &str, line: usize, severity: Severity) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        severity,
        file: file.to_string(),
        line,
        what: format!("{rule_id} at {file}:{line}"),
        why: "test finding rationale".to_string(),
        fix: "apply deterministic fix".to_string(),
        snippet: String::new(),
    }
}

#[test]
fn parallel_read_only_steps_overlap_and_preserve_submission_order() {
    let scheduler = StepScheduler::new(4);
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let overlap_barrier = Arc::new(Barrier::new(4));

    let steps: Vec<ScheduledStep<'_, usize>> = (0..4)
        .map(|idx| {
            let active = Arc::clone(&active);
            let peak = Arc::clone(&peak);
            let barrier = Arc::clone(&overlap_barrier);
            ScheduledStep::read_only(format!("read_{idx}"), move || {
                let now = active.fetch_add(1, Ordering::AcqRel) + 1;
                peak.fetch_max(now, Ordering::AcqRel);
                barrier.wait();
                active.fetch_sub(1, Ordering::AcqRel);
                idx * 10
            })
        })
        .collect();

    let (outcomes, telemetry) = scheduler.execute(steps, None);
    let values: Vec<usize> = outcomes
        .into_iter()
        .filter_map(|o| match o {
            StepOutcome::Executed(v) => Some(v),
            StepOutcome::Skipped { .. } => None,
        })
        .collect();
    assert_eq!(values, vec![0, 10, 20, 30]);
    assert_eq!(
        peak.load(Ordering::Acquire),
        4,
        "expected all 4 ReadOnly steps to overlap simultaneously"
    );
    assert_eq!(telemetry.executed_steps, 4);
    assert_eq!(telemetry.skipped_steps, 0);
    assert!(telemetry.parallel_speedup >= 1.0);
}

#[test]
fn cargo_build_steps_are_mutually_exclusive_while_cpu_steps_overlap() {
    let scheduler = StepScheduler::new(4);
    let cargo_active = Arc::new(AtomicUsize::new(0));
    let cargo_peak = Arc::new(AtomicUsize::new(0));
    let cpu_overlapped_cargo = Arc::new(AtomicBool::new(false));
    let sync = Arc::new((Mutex::new((false, false)), Condvar::new()));

    let cargo_1 = {
        let cargo_active = Arc::clone(&cargo_active);
        let cargo_peak = Arc::clone(&cargo_peak);
        let sync = Arc::clone(&sync);
        ScheduledStep::cargo_build("cargo_clippy", move || {
            let now = cargo_active.fetch_add(1, Ordering::AcqRel) + 1;
            cargo_peak.fetch_max(now, Ordering::AcqRel);
            {
                let mut guard = sync.0.lock().expect("sync lock");
                guard.0 = true;
                sync.1.notify_all();
                while !guard.1 {
                    guard = sync.1.wait(guard).expect("sync wait");
                }
            }
            cargo_active.fetch_sub(1, Ordering::AcqRel);
            "cargo_clippy".to_string()
        })
    };

    let cargo_2 = {
        let cargo_active = Arc::clone(&cargo_active);
        let cargo_peak = Arc::clone(&cargo_peak);
        ScheduledStep::cargo_build("cargo_test", move || {
            let now = cargo_active.fetch_add(1, Ordering::AcqRel) + 1;
            cargo_peak.fetch_max(now, Ordering::AcqRel);
            cargo_active.fetch_sub(1, Ordering::AcqRel);
            "cargo_test".to_string()
        })
    };

    let cpu_1 = {
        let cargo_active = Arc::clone(&cargo_active);
        let overlapped = Arc::clone(&cpu_overlapped_cargo);
        let sync = Arc::clone(&sync);
        ScheduledStep::read_only("d0_scan", move || {
            let mut guard = sync.0.lock().expect("sync lock");
            while !guard.0 {
                guard = sync.1.wait(guard).expect("sync wait");
            }
            if cargo_active.load(Ordering::Acquire) > 0 {
                overlapped.store(true, Ordering::Release);
            }
            guard.1 = true;
            sync.1.notify_all();
            "d0_scan".to_string()
        })
    };

    let cpu_2 = ScheduledStep::read_only("antislop", || "antislop".to_string());

    let steps = vec![cargo_1, cargo_2, cpu_1, cpu_2];
    let (outcomes, telemetry) = scheduler.execute(steps, None);
    assert_eq!(outcomes.len(), 4);
    assert_eq!(telemetry.executed_steps, 4);
    assert_eq!(
        cargo_peak.load(Ordering::Acquire),
        1,
        "CargoBuild steps must never exceed concurrency 1"
    );
    assert!(
        cpu_overlapped_cargo.load(Ordering::Acquire),
        "ReadOnly Cpu steps should overlap concurrently with a CargoBuild step"
    );
}

#[test]
fn exclusive_write_acts_as_full_read_write_barrier() {
    let scheduler = StepScheduler::new(4);
    let timeline: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
    let active_any = Arc::new(AtomicUsize::new(0));
    let write_saw_other_active = Arc::new(AtomicBool::new(false));
    let pre_barrier = Arc::new(Barrier::new(2));
    let post_barrier = Arc::new(Barrier::new(2));

    let push_step = |label: &'static str, barrier: Arc<Barrier>| {
        let tl = Arc::clone(&timeline);
        let active = Arc::clone(&active_any);
        ScheduledStep::read_only(label, move || {
            active.fetch_add(1, Ordering::AcqRel);
            barrier.wait();
            tl.lock().expect("timeline lock").push(label);
            active.fetch_sub(1, Ordering::AcqRel);
        })
    };

    let tl_w = Arc::clone(&timeline);
    let active_w = Arc::clone(&active_any);
    let overlap_w = Arc::clone(&write_saw_other_active);
    let write_step = ScheduledStep::exclusive_write("write_barrier", move || {
        if active_w.load(Ordering::Acquire) != 0 {
            overlap_w.store(true, Ordering::Release);
        }
        tl_w.lock().expect("timeline lock").push("write_start");
        if active_w.load(Ordering::Acquire) != 0 {
            overlap_w.store(true, Ordering::Release);
        }
        tl_w.lock().expect("timeline lock").push("write_end");
    });

    let steps = vec![
        push_step("pre_1", Arc::clone(&pre_barrier)),
        push_step("pre_2", pre_barrier),
        write_step,
        push_step("post_1", Arc::clone(&post_barrier)),
        push_step("post_2", post_barrier),
    ];

    let _ = scheduler.execute(steps, None);
    assert!(
        !write_saw_other_active.load(Ordering::Acquire),
        "ExclusiveWrite must run with zero active readers"
    );

    let events = timeline.lock().expect("timeline lock").clone();
    let w_start = events
        .iter()
        .position(|&e| e == "write_start")
        .expect("write_start recorded");
    let w_end = events
        .iter()
        .position(|&e| e == "write_end")
        .expect("write_end recorded");
    assert_eq!(w_end, w_start + 1);

    for pre in ["pre_1", "pre_2"] {
        let pos = events.iter().position(|&e| e == pre).expect("pre recorded");
        assert!(pos < w_start, "{pre} must finish before write barrier");
    }
    for post in ["post_1", "post_2"] {
        let pos = events
            .iter()
            .position(|&e| e == post)
            .expect("post recorded");
        assert!(pos > w_end, "{post} must start after write barrier");
    }
}

#[test]
fn glob_filter_skips_non_matching_steps_and_records_telemetry() {
    let scheduler = StepScheduler::new(4);
    let go_ran = Arc::new(AtomicBool::new(false));
    let rust_ran = Arc::new(AtomicBool::new(false));

    let go_flag = Arc::clone(&go_ran);
    let rust_flag = Arc::clone(&rust_ran);

    let steps = vec![
        ScheduledStep::read_only("rust_step", move || {
            rust_flag.store(true, Ordering::Release);
            1usize
        })
        .with_glob_filter(FileGlobFilter::for_langs([Lang::Rust])),
        ScheduledStep::read_only("go_step", move || {
            go_flag.store(true, Ordering::Release);
            2usize
        })
        .with_glob_filter(FileGlobFilter::for_langs([Lang::Go])),
    ];

    let scoped = ["src/lib.rs", "Cargo.toml"];
    let (outcomes, telemetry) = scheduler.execute(steps, Some(&scoped));

    assert!(rust_ran.load(Ordering::Acquire));
    assert!(!go_ran.load(Ordering::Acquire));
    assert_eq!(outcomes[0], StepOutcome::Executed(1));
    assert!(matches!(outcomes[1], StepOutcome::Skipped { .. }));
    assert_eq!(telemetry.executed_steps, 1);
    assert_eq!(telemetry.skipped_steps, 1);
    assert!(!telemetry.records[0].skipped);
    assert!(telemetry.records[1].skipped);
    assert!(
        telemetry.records[1]
            .skip_reason
            .as_deref()
            .is_some_and(|r| r.contains("lang=go"))
    );
}

#[test]
fn batch_chunking_splits_evenly_and_deduplicates_deterministically() {
    let files: Vec<String> = (1..=10).map(|i| format!("src/file_{i:02}.rs")).collect();
    let chunks = partition_file_batches(&files, 4, 2);
    assert_eq!(chunks.len(), 4);
    let lengths: Vec<usize> = chunks.iter().map(Vec::len).collect();
    assert_eq!(lengths, vec![3, 3, 2, 2]);

    let scheduler = StepScheduler::new(4);
    let (findings, telemetry) = scheduler.run_batched_file_step("mock_lint", &files, 2, |chunk| {
        let mut out = Vec::new();
        for path in chunk {
            out.push(sample_finding("RULE_B", path, 10, Severity::Warning));
            out.push(sample_finding("RULE_A", path, 5, Severity::Error));
            // Deliberate duplicate across chunks for a shared root file.
            out.push(sample_finding(
                "RULE_SHARED",
                "Cargo.toml",
                1,
                Severity::Warning,
            ));
        }
        out
    });

    assert_eq!(telemetry.executed_steps, 4);
    // 10 files * 2 unique findings + 1 deduplicated shared finding = 21.
    assert_eq!(findings.len(), 21);
    assert_eq!(findings[0].file, "Cargo.toml");
    assert_eq!(findings[1].file, "src/file_01.rs");
    assert_eq!(findings[1].line, 5);
    assert_eq!(findings[2].file, "src/file_01.rs");
    assert_eq!(findings[2].line, 10);

    // Direct merge helper produces identical deterministic order regardless of batch order.
    let reversed = merge_and_dedup_findings(vec![
        vec![sample_finding("Z", "b.rs", 2, Severity::Warning)],
        vec![
            sample_finding("A", "a.rs", 1, Severity::Error),
            sample_finding("Z", "b.rs", 2, Severity::Warning),
        ],
    ]);
    assert_eq!(reversed.len(), 2);
    assert_eq!(reversed[0].file, "a.rs");
    assert_eq!(reversed[1].file, "b.rs");
}

#[test]
fn single_pass_git_snapshot_reused_across_changed_hunk_check() {
    let temp = tempfile::tempdir().expect("create temp git repo");
    let root = temp.path();

    let run_git = |args: &[&str]| {
        let status = Command::new("git")
            .args(args)
            .current_dir(root)
            .status()
            .expect("spawn git");
        assert!(status.success(), "git {args:?} failed");
    };

    run_git(&["init", "-q"]);
    run_git(&["config", "user.email", "test@example.com"]);
    run_git(&["config", "user.name", "Test User"]);

    fs::create_dir_all(root.join("src")).expect("create src");
    fs::write(
        root.join("src/lib.rs"),
        "pub fn ok() -> &'static str {\n    \"/Users/legacy/path\"\n}\n",
    )
    .expect("write baseline file");
    run_git(&["add", "."]);
    run_git(&["commit", "-q", "-m", "baseline"]);

    // Add a new finding only on line 5 while leaving line 2 untouched.
    fs::write(
        root.join("src/lib.rs"),
        "pub fn ok() -> &'static str {\n    \"/Users/legacy/path\"\n}\npub fn newly_added() -> &'static str {\n    \"/Users/jdoe/secret\"\n}\n",
    )
    .expect("modify file");

    let snap = GitSnapshot::capture(root, GitDiffMode::WithHunks).expect("capture snapshot");
    assert!(snap.git_commands_run <= 3);
    assert!(snap.changed_files.all.contains("src/lib.rs"));

    let mut opts = CheckOptions::default_now();
    opts.scope = ScanScope::ChangedOnly;
    opts.hunk_filter = HunkFilter::ChangedHunksOnly;
    opts.jobs = Some(2);

    let report = run_check(root, &opts, &[]).expect("run_check with single-pass snapshot");
    assert_eq!(report.scheduler.max_jobs, 2);
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule_id == "CORE_HARDCODED_LOCAL_PATH" && f.line == 5),
        "expected changed line 5 finding, got {:?}",
        report.findings
    );
    assert!(
        !report.findings.iter().any(|f| f.line == 2),
        "pre-existing untouched line 2 must be filtered out"
    );
    assert!(report.skipped_preexisting_findings >= 1);
}
