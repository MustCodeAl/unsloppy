//! Staged verification gate orchestration (`unsloppy gate`) with skip-before-work and parallel D0/D1 tracks.

use std::collections::BTreeMap;
use std::path::Path;

use unsloppy_report::builder::{GitDirtyState, ReceiptInput, build_receipt, receipt_to_json};
use unsloppy_scan::walker::git_head_and_dirty;
use unsloppy_schema::config::env_flag;
use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, Layer, Phase, RepoConfig, Status, StepResult,
};
use unsloppy_store::SyncStore;
use unsloppy_sys::atomic_write;

use crate::companion_cache::persist_gate_receipt;
use crate::companion_select::CompanionMask;
use crate::doctor_companions::{merge_with_steps, run_companion_gate_steps};
use crate::native_cache::{CachePolicy, CacheStats, open_cache_store};
use crate::pack::{FailFastMode, GateContext, LanguagePack, ScanScope};
use crate::runner::{
    CheckOptions, CheckReport, GateOptions, GateReport, load_engine_config, run_check_internal,
    select_packs,
};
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
}

fn run_gate_parallel_tracks(
    input: &GateTrackInput<'_>,
) -> Result<(CheckReport, Vec<StepResult>), String> {
    let gate_ctx = GateContext {
        root: input.root,
        phase: input.opts.phase,
        skip_steps: &input.opts.skip_steps,
        fail_fast: input.opts.fail_fast,
        config: input.config,
    };

    let (check_res, pack_batches, comp_steps, zizmor_step) = std::thread::scope(|scope| {
        let h_check = (input.static_plan == StaticAuditPlan::Run).then(|| {
            scope.spawn(|| {
                run_check_internal(
                    input.root,
                    input.check_opts,
                    input.packs,
                    input.d1_covered,
                    input.shared_store,
                )
            })
        });
        let pack_handles: Vec<_> = input
            .enabled_packs
            .iter()
            .map(|pack| scope.spawn(|| pack.run_build_steps(&gate_ctx)))
            .collect();
        let h_comp = scope.spawn(|| {
            let mut out = Vec::new();
            let _ = run_companion_gate_steps(
                input.root,
                input.opts.phase,
                &input.opts.skip_steps,
                input.opts.fail_fast,
                input.config,
                &mut out,
            );
            out
        });
        let h_zizmor = (input.zizmor_plan == ZizmorPlan::Run)
            .then(|| scope.spawn(|| run_gha_zizmor_step(input.root)));

        let batches: Vec<Vec<StepResult>> = pack_handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect();
        let comp = h_comp.join().unwrap_or_default();
        let zizmor = h_zizmor.and_then(|h| h.join().ok());
        let check = match h_check {
            Some(handle) => handle
                .join()
                .unwrap_or_else(|_| Err("static_audit worker panicked".to_string())),
            None => Ok(skipped_check_report()),
        };
        (check, batches, comp, zizmor)
    });

    let check = check_res?;
    let mut steps = Vec::new();
    if input.static_plan == StaticAuditPlan::Run {
        steps.push(build_static_audit_step(&check));
    }
    for pack_steps in pack_batches {
        steps.extend(pack_steps);
    }
    steps.extend(comp_steps);
    if let Some(step) = zizmor_step {
        steps.push(step);
    }
    Ok((check, steps))
}

fn run_gate_sequential_tracks(
    input: &GateTrackInput<'_>,
) -> Result<(CheckReport, Vec<StepResult>), String> {
    let check = if input.static_plan == StaticAuditPlan::Skip {
        skipped_check_report()
    } else {
        run_check_internal(
            input.root,
            input.check_opts,
            input.packs,
            input.d1_covered,
            input.shared_store,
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
        if !failed_already && input.zizmor_plan == ZizmorPlan::Run {
            steps.push(run_gha_zizmor_step(input.root));
        }
    }
    Ok((check, steps))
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
    let d1_covered =
        CompanionMask::d1_covered_companions(opts.phase, &opts.skip_steps, &enabled_packs);
    let shared_store = open_cache_store(root, CachePolicy::Auto);
    let check_opts = CheckOptions {
        scope: ScanScope::FullRepo,
        lang_filter: opts.lang_filter,
        today_ymd: opts.today_ymd.clone(),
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
    };

    let (check, steps) = if opts.phase != Phase::PreCommit && opts.fail_fast == FailFastMode::RunAll
    {
        run_gate_parallel_tracks(&track_input)?
    } else {
        run_gate_sequential_tracks(&track_input)?
    };

    let (git_head, dirty_flag) = git_head_and_dirty(root);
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
    })
}
