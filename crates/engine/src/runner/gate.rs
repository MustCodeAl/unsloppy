//! Staged verification gate orchestration (`unsloppy gate`) with lock-aware scheduling and single-pass git state.

use std::collections::BTreeMap;
use std::path::Path;

use unsloppy_report::builder::{GitDirtyState, ReceiptInput, build_receipt, receipt_to_json};
use unsloppy_scan::git_snapshot::{GitDiffMode, GitSnapshot};
use unsloppy_schema::config::env_flag;
use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, Finding, Lang, Layer, Phase, RepoConfig, Severity, Status,
    StepResult,
};
use unsloppy_store::SyncStore;
use unsloppy_sys::atomic_write;

use super::{
    CheckOptions, CheckReport, GateOptions, GateReport, load_engine_config, run_check_internal,
    select_packs,
};
use crate::companion_auditmysite::{run_auditmysite_gate_step, should_run_auditmysite_gate};
use crate::companion_cache::persist_gate_receipt;
use crate::companion_gate_steps::{
    collect_gate_companion_statuses, planned_companion_gate_steps, run_companion_gate_steps,
};
use crate::companion_select::CompanionMask;
use crate::doctor_companions::merge_with_steps;
use crate::native_cache::{CachePolicy, CacheStats, open_cache_store};
use crate::pack::{FailFastMode, GateContext, LanguagePack, ScanScope};
use crate::scheduler::{ScheduledStep, SchedulerTelemetry, StepOutcome, StepScheduler};
use crate::step_exec::{
    GateScopeGuard, repo_has_gha_workflows, run_gha_zizmor_step, should_skip_step,
};

fn skipped_check_report() -> CheckReport {
    CheckReport {
        findings: Vec::new(),
        summary: AuditSummary {
            files_scanned: 0,
            errors: 0,
            warnings: 0,
            waived_count: 0,
            stale_waivers: 0,
            score: 100,
            duration_ms: 0,
        },
        assumptions: CodeAssumptions::default(),
        cache_stats: CacheStats::default(),
        skipped_preexisting_findings: 0,
        scheduler: SchedulerTelemetry::default(),
        companions: Vec::new(),
    }
}

fn build_static_audit_step(check: &CheckReport) -> StepResult {
    let status = if check.summary.errors > 0 {
        Status::Fail
    } else {
        Status::Pass
    };
    StepResult {
        name: "static_audit".to_string(),
        layer: Layer::StaticD0,
        status,
        duration_ms: check.summary.duration_ms,
        summary: format!(
            "{} error(s), {} warning(s) across {} files (score {}/100)",
            check.summary.errors,
            check.summary.warnings,
            check.summary.files_scanned,
            check.summary.score
        ),
        details: Vec::new(),
        test_counts: None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StaticAuditPlan {
    Run,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZizmorPlan {
    Run,
    Skip,
}

struct GateTrackInput<'a> {
    root: &'a Path,
    opts: &'a GateOptions,
    config: &'a RepoConfig,
    packs: &'a [&'a dyn LanguagePack],
    enabled_packs: &'a [&'a dyn LanguagePack],
    check_opts: &'a CheckOptions,
    static_plan: StaticAuditPlan,
    zizmor_plan: ZizmorPlan,
    d1_covered: CompanionMask,
    shared_store: Option<&'a SyncStore>,
    git_snapshot: Option<&'a GitSnapshot>,
    scheduler: StepScheduler,
}

enum GateTrackResult {
    StaticAudit(Result<CheckReport, String>),
    PackBuild(Vec<StepResult>),
    CompanionStep(StepResult),
    Auditmysite((StepResult, Vec<Finding>)),
    Zizmor(StepResult),
}

fn run_gate_parallel_tracks(
    input: &GateTrackInput<'_>,
) -> Result<(CheckReport, Vec<StepResult>, SchedulerTelemetry), String> {
    let gate_ctx = GateContext {
        root: input.root,
        phase: input.opts.phase,
        skip_steps: &input.opts.skip_steps,
        fail_fast: input.opts.fail_fast,
        config: input.config,
    };

    let mut scheduled: Vec<ScheduledStep<'_, GateTrackResult>> =
        Vec::with_capacity(input.enabled_packs.len() + 3);

    if input.static_plan == StaticAuditPlan::Run {
        scheduled.push(ScheduledStep::read_only("static_audit", || {
            GateTrackResult::StaticAudit(run_check_internal(
                input.root,
                input.check_opts,
                input.packs,
                input.d1_covered,
                input.shared_store,
                input.git_snapshot,
            ))
        }));
    }

    for &pack in input.enabled_packs {
        let name = format!("build_{}", pack.lang().as_str());
        let ctx_ref = &gate_ctx;
        let step = if pack.lang() == Lang::Rust {
            ScheduledStep::cargo_build(name, move || {
                GateTrackResult::PackBuild(pack.run_build_steps(ctx_ref))
            })
        } else {
            ScheduledStep::read_only(name, move || {
                GateTrackResult::PackBuild(pack.run_build_steps(ctx_ref))
            })
        };
        scheduled.push(step);
    }

    for spec in planned_companion_gate_steps(
        input.root,
        input.opts.phase,
        &input.opts.skip_steps,
        input.config,
    ) {
        let root = input.root;
        let runner = spec.runner;
        scheduled.push(ScheduledStep::read_only(spec.step_name, move || {
            GateTrackResult::CompanionStep(runner(root))
        }));
    }

    if input.d1_covered.contains(CompanionMask::AUDITMYSITE) {
        scheduled.push(ScheduledStep::read_only("auditmysite", || {
            GateTrackResult::Auditmysite(run_auditmysite_gate_step(input.root, input.config))
        }));
    }
    if input.zizmor_plan == ZizmorPlan::Run {
        scheduled.push(ScheduledStep::read_only("gha_zizmor", || {
            GateTrackResult::Zizmor(run_gha_zizmor_step(input.root))
        }));
    }

    let (outcomes, telemetry) = input.scheduler.execute(scheduled, None);
    let mut check_opt: Option<CheckReport> = None;
    let mut pack_batches: Vec<Vec<StepResult>> = Vec::new();
    let mut comp_steps: Vec<StepResult> = Vec::new();
    let mut auditmysite_res: Option<(StepResult, Vec<Finding>)> = None;
    let mut zizmor_step: Option<StepResult> = None;

    for outcome in outcomes {
        if let StepOutcome::Executed(res) = outcome {
            match res {
                GateTrackResult::StaticAudit(check_res) => check_opt = Some(check_res?),
                GateTrackResult::PackBuild(batch) => pack_batches.push(batch),
                GateTrackResult::CompanionStep(step) => comp_steps.push(step),
                GateTrackResult::Auditmysite(res) => auditmysite_res = Some(res),
                GateTrackResult::Zizmor(step) => zizmor_step = Some(step),
            }
        }
    }

    let mut check = check_opt.unwrap_or_else(skipped_check_report);
    let mut steps = Vec::new();
    if input.static_plan == StaticAuditPlan::Run {
        steps.push(build_static_audit_step(&check));
    }
    for pack_steps in pack_batches {
        steps.extend(pack_steps);
    }
    steps.extend(comp_steps);
    if let Some((step, am_findings)) = auditmysite_res {
        steps.push(step);
        merge_auditmysite_findings(&mut check, &input.config.disabled_rules, am_findings);
    }
    if let Some(step) = zizmor_step {
        steps.push(step);
    }
    Ok((check, steps, telemetry))
}

fn run_gate_sequential_tracks(
    input: &GateTrackInput<'_>,
) -> Result<(CheckReport, Vec<StepResult>, SchedulerTelemetry), String> {
    let mut check = if input.static_plan == StaticAuditPlan::Skip {
        skipped_check_report()
    } else {
        run_check_internal(
            input.root,
            input.check_opts,
            input.packs,
            input.d1_covered,
            input.shared_store,
            input.git_snapshot,
        )?
    };
    let mut steps = Vec::new();
    if input.static_plan == StaticAuditPlan::Run {
        steps.push(build_static_audit_step(&check));
    }

    let mut failed_already = steps.iter().any(|s| s.status == Status::Fail);
    if input.opts.phase != Phase::PreCommit && !failed_already {
        let gate_ctx = GateContext {
            root: input.root,
            phase: input.opts.phase,
            skip_steps: &input.opts.skip_steps,
            fail_fast: input.opts.fail_fast,
            config: input.config,
        };
        for pack in input.enabled_packs {
            if failed_already {
                break;
            }
            let pack_steps = pack.run_build_steps(&gate_ctx);
            if pack_steps.iter().any(|s| s.status == Status::Fail) {
                failed_already = true;
            }
            steps.extend(pack_steps);
        }
        if !failed_already
            && run_companion_gate_steps(
                input.root,
                input.opts.phase,
                &input.opts.skip_steps,
                input.opts.fail_fast,
                input.config,
                &mut steps,
            )
        {
            failed_already = true;
        }
        if !failed_already && input.d1_covered.contains(CompanionMask::AUDITMYSITE) {
            let (step, am_findings) = run_auditmysite_gate_step(input.root, input.config);
            steps.push(step);
            merge_auditmysite_findings(&mut check, &input.config.disabled_rules, am_findings);
        }
        if !failed_already && input.zizmor_plan == ZizmorPlan::Run {
            steps.push(run_gha_zizmor_step(input.root));
        }
    }
    let telemetry = check.scheduler.clone();
    Ok((check, steps, telemetry))
}

/// Runs the staged verification gate and writes `.unsloppy/receipt.json` if requested.
///
/// # Errors
/// Returns a clear error message if repository configuration fails or writing the receipt fails.
pub fn run_gate(
    root: &Path,
    mut opts: GateOptions,
    packs: &[&dyn LanguagePack],
) -> Result<GateReport, String> {
    if !opts.only_steps.is_empty() && opts.skip_steps.is_empty() {
        opts.skip_steps
            .push(format!("--only:{}", opts.only_steps.join(",")));
    }
    let _scope_guard =
        GateScopeGuard::enter(opts.timeout_secs, std::mem::take(&mut opts.only_steps));
    let mut config = load_engine_config(root)?;
    merge_with_steps(&mut config.rust_deep_checks, &opts.with_steps)?;
    let enabled_packs = select_packs(root, &config, opts.lang_filter, packs);
    let static_plan = if should_skip_step(&opts.skip_steps, "static_audit", "static_audit") {
        StaticAuditPlan::Skip
    } else {
        StaticAuditPlan::Run
    };
    let zizmor_plan = if opts.phase == Phase::PrePr
        && !should_skip_step(&opts.skip_steps, "gha_zizmor", "gha_zizmor")
        && repo_has_gha_workflows(root)
    {
        ZizmorPlan::Run
    } else {
        ZizmorPlan::Skip
    };
    let mut d1_covered =
        CompanionMask::d1_covered_companions(opts.phase, &opts.skip_steps, &enabled_packs);
    if should_run_auditmysite_gate(&config, opts.phase, &opts.skip_steps) {
        d1_covered = d1_covered.union(CompanionMask::AUDITMYSITE);
    }
    let shared_store = open_cache_store(root, CachePolicy::Auto);
    let git_snapshot = GitSnapshot::capture(root, GitDiffMode::StatusOnly);
    let scheduler = StepScheduler::from_env(opts.jobs);
    let check_opts = CheckOptions {
        scope: ScanScope::FullRepo,
        lang_filter: opts.lang_filter,
        today_ymd: opts.today_ymd.clone(),
        jobs: opts.jobs,
        ..CheckOptions::default_now()
    };
    let track_input = GateTrackInput {
        root,
        opts: &opts,
        config: &config,
        packs,
        enabled_packs: &enabled_packs,
        check_opts: &check_opts,
        static_plan,
        zizmor_plan,
        d1_covered,
        shared_store: shared_store.as_ref(),
        git_snapshot: git_snapshot.as_ref(),
        scheduler,
    };

    let (check, steps, telemetry) =
        if opts.phase != Phase::PreCommit && opts.fail_fast == FailFastMode::RunAll {
            run_gate_parallel_tracks(&track_input)?
        } else {
            run_gate_sequential_tracks(&track_input)?
        };

    let (git_head, dirty_flag) = git_snapshot
        .as_ref()
        .map_or((None, false), GitSnapshot::head_and_dirty);
    let git_dirty = if dirty_flag {
        GitDirtyState::Dirty
    } else {
        GitDirtyState::Clean
    };

    let mut toolchain_versions = BTreeMap::new();
    let mut lockfile_hashes = BTreeMap::new();
    let prov_batches: Vec<(BTreeMap<String, String>, BTreeMap<String, String>)> =
        std::thread::scope(|scope| {
            let handles: Vec<_> = enabled_packs
                .iter()
                .map(|pack| scope.spawn(|| pack.collect_provenance(root)))
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
    for (tools, locks) in prov_batches {
        toolchain_versions.extend(tools);
        lockfile_hashes.extend(locks);
    }

    let companions = collect_gate_companion_statuses(
        root,
        opts.phase,
        &opts.skip_steps,
        &check.companions,
        &steps,
    );

    let receipt = build_receipt(ReceiptInput {
        generated_at: opts.generated_at,
        git_head,
        git_dirty,
        toolchain_versions,
        lockfile_hashes,
        steps: steps.clone(),
        skipped_steps: opts.skip_steps,
        assumptions: check.assumptions.clone(),
        audit: check.summary.clone(),
    });

    if let Some(ref rel_or_abs) = opts.receipt_path {
        let target = root.join(rel_or_abs);
        let json = receipt_to_json(&receipt)?;
        if let Err(err) = atomic_write(&target, json.as_bytes()) {
            return Err(format!(
                "Verification finished, but writing receipt to '{}' failed: {err}.",
                target.display()
            ));
        }
    }

    if !env_flag("NO_CACHE") && root.join(".git").exists() {
        persist_gate_receipt(root, shared_store.as_ref(), &receipt);
    }

    Ok(GateReport {
        check,
        steps,
        receipt,
        strict: opts.strict,
        scheduler: telemetry,
        companions,
    })
}

fn merge_auditmysite_findings(
    check: &mut CheckReport,
    disabled_rules: &[String],
    am_findings: Vec<Finding>,
) {
    for f in am_findings {
        if disabled_rules.iter().any(|r| r == &f.rule_id) {
            continue;
        }
        match f.severity {
            Severity::Error => check.summary.errors += 1,
            Severity::Warning => check.summary.warnings += 1,
        }
        check.findings.push(f);
    }
}
