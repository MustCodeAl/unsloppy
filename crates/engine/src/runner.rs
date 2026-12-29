//! Top-level workflows for `check`, `gate`, `doctor`, and `init`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use unsloppy_report::builder::{GitDirtyState, ReceiptInput, build_receipt, receipt_to_json};
use unsloppy_scan::walker::{ScannedFile, discover_files, git_head_and_dirty};
use unsloppy_schema::config::{env_flag, load_repo_config};
use unsloppy_schema::time::{now_utc_iso8601, today_ymd};
use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, Finding, Lang, Layer, Phase, RepoConfig, Status, StepResult,
    VerificationReceipt,
};
use unsloppy_sys::atomic_write;

use crate::check_helpers::{
    FinalizeInput, RatchetScope, finalize_check_findings, select_check_indices,
};
use crate::companion_cache::{CompanionFingerprints, persist_check_run, persist_gate_receipt};
use crate::companion_findings::{CompanionRequest, collect_companion_findings};
use crate::companion_util::WorkspaceFiles;
use crate::doctor_companions::{merge_with_steps, run_companion_gate_steps};
pub use crate::native_cache::{CachePolicy, CacheStats};
use crate::native_cache::{
    PrunePolicy, RepoLevelScope, compute_engine_epoch, open_cache_store, scan_core_cached,
    scan_pack_cached,
};
pub use crate::pack::{CompanionMode, HunkFilter, ScanScope};
use crate::pack::{
    DoctorCheck, FailFastMode, GateContext, InitAction, InitExecutable, LanguagePack, ScanContext,
};
use crate::step_exec::{repo_has_gha_workflows, run_gha_zizmor_step};

/// Apply mode for `unsloppy init`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    /// Preview actions without modifying files on disk.
    DryRun,
    /// Atomically write starter configs and hooks to disk.
    Apply,
}

/// Options controlling `unsloppy check`.
#[derive(Debug, Clone)]
pub struct CheckOptions {
    /// Scan whole workspace or changed files only.
    pub scope: ScanScope,
    /// Optional language filter (`None` enables all detected/configured packs).
    pub lang_filter: Option<Lang>,
    /// Today's `YYYY-MM-DD` date (injected explicitly for deterministic tests).
    pub today_ymd: String,
    /// Optional exact repository-relative paths to scan (empty scans according to `scope`).
    pub files: Vec<String>,
    /// Optional git diff hunk filter restricting findings to added/modified lines.
    pub hunk_filter: HunkFilter,
    /// Controls whether external companion tools run on cache misses.
    pub companion_mode: CompanionMode,
    /// Controls whether Turso per-file D0 caching is active.
    pub cache_mode: CachePolicy,
}

impl CheckOptions {
    /// Builds default check options using the current UTC date.
    #[must_use]
    pub fn default_now() -> Self {
        Self {
            scope: ScanScope::FullRepo,
            lang_filter: None,
            today_ymd: today_ymd(),
            files: Vec::new(),
            hunk_filter: HunkFilter::AllLines,
            companion_mode: CompanionMode::Full,
            cache_mode: CachePolicy::Auto,
        }
    }
}

/// Complete output from `unsloppy check`.
#[derive(Debug, Clone)]
pub struct CheckReport {
    /// Active findings after applying valid waivers.
    pub findings: Vec<Finding>,
    /// Aggregate summary counts and score.
    pub summary: AuditSummary,
    /// Escape hatches collected across active packs.
    pub assumptions: CodeAssumptions,
    /// Turso per-file D0 cache statistics for this run.
    pub cache_stats: CacheStats,
    /// Count of pre-existing findings on untouched lines filtered out by `HunkFilter::ChangedHunksOnly`.
    pub skipped_preexisting_findings: usize,
}

/// Options controlling `unsloppy gate`.
#[derive(Debug, Clone)]
pub struct GateOptions {
    /// Target verification phase (`PreCommit` stops after static D0; `PostBuild`/`PrePr` also run D1).
    pub phase: Phase,
    /// Optional language filter.
    pub lang_filter: Option<Lang>,
    /// Steps skipped via `--skip`.
    pub skip_steps: Vec<String>,
    /// Extra deep Rust tools enabled via `--with` (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
    pub with_steps: Vec<String>,
    /// Whether to stop running subsequent steps after a failure.
    pub fail_fast: FailFastMode,
    /// Optional path where `receipt.json` should be written atomically.
    pub receipt_path: Option<String>,
    /// Today's UTC date string (`YYYY-MM-DD`).
    pub today_ymd: String,
    /// Timestamp (`YYYY-MM-DDTHH:MM:SSZ`) for receipt creation.
    pub generated_at: String,
}

impl GateOptions {
    /// Builds default gate options using current UTC time.
    #[must_use]
    pub fn default_now(phase: Phase) -> Self {
        Self {
            phase,
            lang_filter: None,
            skip_steps: Vec::new(),
            with_steps: Vec::new(),
            fail_fast: FailFastMode::RunAll,
            receipt_path: None,
            today_ymd: today_ymd(),
            generated_at: now_utc_iso8601(),
        }
    }
}

/// Complete output from `unsloppy gate`.
#[derive(Debug, Clone)]
pub struct GateReport {
    /// Static check findings.
    pub check: CheckReport,
    /// Executed step outcomes.
    pub steps: Vec<StepResult>,
    /// Resulting verification receipt.
    pub receipt: VerificationReceipt,
}

/// Runs fast deterministic static D0 checks across `unsloppy-scan` and matching language packs.
///
/// # Errors
/// Returns a self-explanatory message if `unsloppy.toml` or `.unsloppy/baseline.json` is malformed.
pub fn run_check(
    root: &Path,
    opts: &CheckOptions,
    packs: &[&dyn LanguagePack],
) -> Result<CheckReport, String> {
    let start = Instant::now();
    let config = load_engine_config(root)?;
    let all_files = discover_files(root, &config);
    let existing_files: BTreeSet<String> = all_files.iter().map(|f| f.rel_path.clone()).collect();
    let disabled: BTreeSet<&str> = config.disabled_rules.iter().map(String::as_str).collect();
    let companion_fps = if opts.companion_mode == CompanionMode::Skip {
        CompanionFingerprints::default()
    } else {
        CompanionFingerprints::compute(
            root,
            &all_files,
            &config,
            opts.scope,
            opts.lang_filter,
            &disabled,
        )
    };

    let (selected_indices, changed_hunks) =
        select_check_indices(root, opts.scope, &opts.files, opts.hunk_filter, &all_files);
    let selected_files: Vec<ScannedFile> = if selected_indices.len() == all_files.len() {
        all_files.clone()
    } else {
        selected_indices
            .iter()
            .map(|&i| all_files[i].clone())
            .collect()
    };
    let enabled_packs = select_packs(root, &config, opts.lang_filter, packs);

    let full_ctx = ScanContext {
        root,
        files: &all_files,
        config: &config,
    };
    let selected_ctx = ScanContext {
        root,
        files: &selected_files,
        config: &config,
    };

    let store = open_cache_store(root, opts.cache_mode);
    let engine_epoch = compute_engine_epoch(&config);
    let prune = if opts.scope == ScanScope::FullRepo
        && opts.files.is_empty()
        && opts.lang_filter.is_none()
        && opts.hunk_filter == HunkFilter::AllLines
    {
        PrunePolicy::PruneDeleted
    } else {
        PrunePolicy::KeepExisting
    };
    let repo_level = if opts.files.is_empty() {
        RepoLevelScope::Run
    } else {
        RepoLevelScope::Skip
    };

    let mut assumptions = CodeAssumptions::default();
    let workspace_files = if selected_files.is_empty() {
        WorkspaceFiles::Empty
    } else {
        WorkspaceFiles::HasSources
    };
    let changed_set: Option<BTreeSet<&str>> = if opts.scope == ScanScope::ChangedOnly
        || !opts.files.is_empty()
        || changed_hunks.is_some()
    {
        Some(selected_files.iter().map(|f| f.rel_path.as_str()).collect())
    } else {
        None
    };

    let ((core_out, core_stats), pack_scans, companion_findings) = std::thread::scope(|scope| {
        let comp_req = CompanionRequest {
            root,
            workspace_files,
            changed_files: changed_set.as_ref(),
            config: &config,
            lang_filter: opts.lang_filter,
            disabled_rules: &disabled,
            fingerprints: &companion_fps,
            mode: opts.companion_mode,
        };
        let h_comp = scope.spawn(move || collect_companion_findings(&comp_req));
        let h_core = scope.spawn(|| {
            scan_core_cached(
                &selected_ctx,
                opts.lang_filter,
                store.as_ref(),
                &engine_epoch,
                prune,
                repo_level,
            )
        });
        let pack_handles: Vec<_> = enabled_packs
            .iter()
            .map(|pack| {
                scope.spawn(|| {
                    scan_pack_cached(
                        *pack,
                        &full_ctx,
                        &selected_ctx,
                        &selected_indices,
                        store.as_ref(),
                        &engine_epoch,
                        prune,
                    )
                })
            })
            .collect();
        let mut scans = Vec::with_capacity(pack_handles.len());
        for handle in pack_handles {
            if let Ok(scan) = handle.join() {
                scans.push(scan);
            }
        }
        let core_res = h_core.join().unwrap_or_default();
        let comp_res = h_comp.join().unwrap_or_default();
        (core_res, scans, comp_res)
    });

    let mut cache_stats = core_stats;
    let mut raw_findings = core_out.findings;
    for (scan, pack_stats) in pack_scans {
        cache_stats.merge(pack_stats);
        raw_findings.extend(
            scan.findings
                .into_iter()
                .filter(|f| !disabled.contains(f.rule_id.as_str())),
        );
        assumptions.allow_attributes += scan.assumptions.allow_attributes;
        assumptions.unsafe_blocks += scan.assumptions.unsafe_blocks;
        assumptions.ffi_externs += scan.assumptions.ffi_externs;
        assumptions.inline_asm += scan.assumptions.inline_asm;
        for (cap, count) in scan.assumptions.capabilities {
            if count > 0 {
                let entry = assumptions.capabilities.entry(cap).or_insert(0);
                *entry = entry.saturating_add(count);
            }
        }
    }
    raw_findings.extend(companion_findings);

    let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let finalized = finalize_check_findings(
        raw_findings,
        &mut assumptions,
        &FinalizeInput {
            root,
            config: &config,
            inline_waivers: &core_out.inline_waivers,
            existing_files: &existing_files,
            today_ymd: &opts.today_ymd,
            files_scanned: selected_files.len(),
            run_ratchet: if opts.files.is_empty() {
                RatchetScope::Evaluate
            } else {
                RatchetScope::Skip
            },
            changed_hunks: changed_hunks.as_ref(),
            duration_ms,
        },
    )?;

    if opts.cache_mode == CachePolicy::Auto
        && opts.files.is_empty()
        && !env_flag("NO_CACHE")
        && root.join(".git").exists()
    {
        persist_check_run(root, opts.scope, &finalized.summary, &finalized.findings);
    }

    Ok(CheckReport {
        findings: finalized.findings,
        summary: finalized.summary,
        assumptions,
        cache_stats,
        skipped_preexisting_findings: finalized.skipped_preexisting_findings,
    })
}

/// Runs the staged verification gate and writes `.unsloppy/receipt.json` if requested.
///
/// # Errors
/// Returns a clear error message if repository configuration fails or writing the receipt fails.
pub fn run_gate(
    root: &Path,
    opts: GateOptions,
    packs: &[&dyn LanguagePack],
) -> Result<GateReport, String> {
    let mut config = load_engine_config(root)?;
    merge_with_steps(&mut config.rust_deep_checks, &opts.with_steps)?;
    let check_opts = CheckOptions {
        scope: ScanScope::FullRepo,
        lang_filter: opts.lang_filter,
        today_ymd: opts.today_ymd,
        ..CheckOptions::default_now()
    };
    let check = run_check(root, &check_opts, packs)?;
    let enabled_packs = select_packs(root, &config, opts.lang_filter, packs);

    let mut steps = Vec::new();
    let static_skipped = opts.skip_steps.iter().any(|s| s == "static_audit");
    if !static_skipped {
        let status = if check.summary.errors > 0 {
            Status::Fail
        } else {
            Status::Pass
        };
        steps.push(StepResult {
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
        });
    }

    let mut failed_already = steps.iter().any(|s| s.status == Status::Fail);
    if opts.phase != Phase::PreCommit
        && !(opts.fail_fast == FailFastMode::StopOnFailure && failed_already)
    {
        let gate_ctx = GateContext {
            root,
            phase: opts.phase,
            skip_steps: &opts.skip_steps,
            fail_fast: opts.fail_fast,
            config: &config,
        };
        if opts.fail_fast == FailFastMode::RunAll && enabled_packs.len() > 1 {
            let batches: Vec<Vec<StepResult>> = std::thread::scope(|scope| {
                let handles: Vec<_> = enabled_packs
                    .iter()
                    .map(|pack| scope.spawn(|| pack.run_build_steps(&gate_ctx)))
                    .collect();
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            for pack_steps in batches {
                if pack_steps.iter().any(|s| s.status == Status::Fail) {
                    failed_already = true;
                }
                steps.extend(pack_steps);
            }
        } else {
            for pack in &enabled_packs {
                if opts.fail_fast == FailFastMode::StopOnFailure && failed_already {
                    break;
                }
                let pack_steps = pack.run_build_steps(&gate_ctx);
                if pack_steps.iter().any(|s| s.status == Status::Fail) {
                    failed_already = true;
                }
                steps.extend(pack_steps);
            }
        }
        if !(opts.fail_fast == FailFastMode::StopOnFailure && failed_already)
            && run_companion_gate_steps(
                root,
                opts.phase,
                &opts.skip_steps,
                opts.fail_fast,
                &config,
                &mut steps,
            )
        {
            failed_already = true;
        }
        if opts.phase == Phase::PrePr
            && !(opts.fail_fast == FailFastMode::StopOnFailure && failed_already)
            && !opts.skip_steps.iter().any(|s| s == "gha_zizmor")
            && repo_has_gha_workflows(root)
        {
            steps.push(run_gha_zizmor_step(root));
        }
    }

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
        atomic_write(&target, json.as_bytes()).map_err(|err| {
            format!(
                "Verification finished, but writing receipt to '{}' failed: {err}.",
                target.display()
            )
        })?;
    }

    if !env_flag("NO_CACHE") && root.join(".git").exists() {
        persist_gate_receipt(root, &receipt);
    }

    Ok(GateReport {
        check,
        steps,
        receipt,
    })
}

/// Runs environment and toolchain diagnostic probes concurrently via `std::thread::scope`.
#[must_use]
pub fn run_doctor(root: &Path, packs: &[&dyn LanguagePack]) -> Vec<DoctorCheck> {
    let config = load_repo_config(root).unwrap_or_default();
    let enabled = select_packs(root, &config, None, packs);
    let mut all_checks = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = enabled
            .iter()
            .map(|pack| scope.spawn(move || pack.doctor_probes(root)))
            .collect();
        for handle in handles {
            if let Ok(list) = handle.join() {
                all_checks.extend(list);
            }
        }
    });
    all_checks.extend(crate::doctor_companions::probe_companions(root));
    crate::doctor_companions::dedup_doctor_checks(&mut all_checks);
    all_checks
}

/// Plans or writes starter configuration files and git hooks across detected packs.
///
/// # Errors
/// Returns an error if writing an initialized file or hook fails.
pub fn run_init(
    root: &Path,
    mode: ApplyMode,
    packs: &[&dyn LanguagePack],
) -> Result<Vec<InitAction>, String> {
    let config = load_engine_config(root)?;
    let enabled = select_packs(root, &config, None, packs);
    let enabled_langs: Vec<Lang> = enabled.iter().map(|p| p.lang()).collect();
    let mut raw_actions = Vec::new();
    for pack in enabled {
        raw_actions.extend(pack.init_actions(root));
    }
    let actions = crate::step_exec::merge_init_actions(raw_actions, &enabled_langs);

    if mode == ApplyMode::Apply {
        for action in &actions {
            if action.disposition == "keep" {
                continue;
            }
            let target = root.join(&action.rel_path);
            atomic_write(&target, action.content.as_bytes()).map_err(|err| {
                format!(
                    "Failed writing initialized file '{}': {err}.",
                    target.display()
                )
            })?;
            #[cfg(unix)]
            if action.executable == InitExecutable::Script {
                use std::os::unix::fs::PermissionsExt;
                let perms = fs::Permissions::from_mode(0o755);
                fs::set_permissions(&target, perms).map_err(|err| {
                    format!(
                        "Wrote '{}', but failed marking it executable: {err}.",
                        target.display()
                    )
                })?;
            }
        }
    }

    Ok(actions)
}

fn load_engine_config(root: &Path) -> Result<RepoConfig, String> {
    match load_repo_config(root) {
        Ok(cfg) => Ok(cfg),
        Err(err) => Err(err.to_string()),
    }
}

fn select_packs<'a>(
    root: &Path,
    config: &RepoConfig,
    lang_filter: Option<Lang>,
    packs: &[&'a dyn LanguagePack],
) -> Vec<&'a dyn LanguagePack> {
    packs
        .iter()
        .copied()
        .filter(|pack| {
            if let Some(target) = lang_filter {
                return pack.lang() == target;
            }
            if !config.languages.is_empty() {
                return config.languages.contains(&pack.lang());
            }
            pack.detect(root)
        })
        .collect()
}
