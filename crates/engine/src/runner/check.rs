//! Check execution pipeline and shared option/report types used by `runner` and `runner::gate`.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;

use unsloppy_scan::git_snapshot::{GitDiffMode, GitSnapshot};
use unsloppy_scan::walker::{ScannedFile, discover_files};
use unsloppy_schema::config::{env_flag, load_repo_config};
use unsloppy_schema::time::{now_utc_iso8601, today_ymd};
use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, CompanionStatus, Finding, Lang, Phase, RepoConfig, Severity,
    Status, StepResult, StrictMode, VerificationReceipt,
};
use unsloppy_store::SyncStore;

use super::check_tracks::{CheckTrackInput, CheckTrackResults, run_check_tracks};
use super::helpers::{FinalizeInput, RatchetScope, finalize_check_findings, select_check_indices};
use crate::companion_cache::{CompanionFingerprints, persist_check_run};
use crate::companion_findings::GitHeadState;
use crate::companion_select::CompanionMask;
use crate::companion_util::WorkspaceFiles;
use crate::native_cache::{
    CachePolicy, CacheStats, PrunePolicy, RepoLevelScope, compute_engine_epoch, open_cache_store,
};
use crate::pack::{
    CompanionMode, FailFastMode, HunkFilter, LanguagePack, PackScan, ScanContext, ScanScope,
};
use crate::scheduler::{SchedulerTelemetry, StepScheduler};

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
    /// Optional `--tool` filter pushed down to skip or narrow external companion execution.
    pub tool_filter: Option<String>,
    /// Optional worker concurrency cap (`--jobs` / `UNSLOPPY_JOBS`; `None` auto-detects).
    pub jobs: Option<usize>,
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
            tool_filter: None,
            jobs: None,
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
    /// Concurrency and parallel speedup telemetry for this check run.
    pub scheduler: SchedulerTelemetry,
    /// Per-companion execution outcomes (`Ran`, `Cached`, or `Skipped { reason }`).
    pub companions: Vec<CompanionStatus>,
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
    /// Strictness policy applied when evaluating [`GateReport::passed`] / [`GateReport::is_clean`].
    pub strict: StrictMode,
    /// Optional per-step subprocess timeout override in seconds (`--timeout`).
    pub timeout_secs: Option<u64>,
    /// Optional allowlist of step names to execute (`--only`; empty runs all non-skipped steps).
    pub only_steps: Vec<String>,
    /// Today's UTC date string (`YYYY-MM-DD`).
    pub today_ymd: String,
    /// Timestamp (`YYYY-MM-DDTHH:MM:SSZ`) for receipt creation.
    pub generated_at: String,
    /// Optional worker concurrency cap (`--jobs` / `UNSLOPPY_JOBS`; `None` auto-detects).
    pub jobs: Option<usize>,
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
            strict: StrictMode::Standard,
            timeout_secs: None,
            only_steps: Vec::new(),
            today_ymd: today_ymd(),
            generated_at: now_utc_iso8601(),
            jobs: None,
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
    /// Strictness policy active for this gate run.
    pub strict: StrictMode,
    /// Concurrency and parallel speedup telemetry for this gate run.
    pub scheduler: SchedulerTelemetry,
    /// Per-companion execution outcomes across D0 and D1 steps.
    pub companions: Vec<CompanionStatus>,
}

impl GateReport {
    /// Returns `true` when the gate passed under its configured [`StrictMode`].
    ///
    /// Under [`StrictMode::Standard`], only `Status::Fail` fails the gate.
    /// Under [`StrictMode::Strict`], `Status::Degraded` steps and static warnings also fail.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.receipt.status != Status::Fail
            && (self.strict == StrictMode::Standard
                || (self.receipt.status != Status::Degraded && self.check.summary.warnings == 0))
    }

    /// Returns `true` when the gate passed under its configured [`StrictMode`].
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.passed()
    }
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
    run_check_internal(root, opts, packs, CompanionMask::NONE, None, None)
}

/// Recomputes `summary.errors` and `summary.warnings` after filtering `report.findings`.
pub fn recompute_summary_counts(report: &mut CheckReport) {
    report.summary.errors = report
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count();
    report.summary.warnings = report.findings.len().saturating_sub(report.summary.errors);
}

pub(crate) fn run_check_internal(
    root: &Path,
    opts: &CheckOptions,
    packs: &[&dyn LanguagePack],
    cached_only_companions: CompanionMask,
    shared_store: Option<&SyncStore>,
    shared_git_snapshot: Option<&GitSnapshot>,
) -> Result<CheckReport, String> {
    let start = Instant::now();
    let config = load_engine_config(root)?;
    let all_files = discover_files(root, &config);
    let existing_files: BTreeSet<String> = all_files.iter().map(|f| f.rel_path.clone()).collect();
    let disabled: BTreeSet<&str> = config.disabled_rules.iter().map(String::as_str).collect();
    let (companion_selection, effective_companion_mode, companion_fps) =
        prepare_companion_run(root, &all_files, &config, opts, &disabled);

    let owned_snapshot = capture_snapshot_if_needed(root, opts, shared_git_snapshot);
    let active_snapshot = shared_git_snapshot.or(owned_snapshot.as_ref());

    let selection = select_check_indices(
        root,
        opts.scope,
        &opts.files,
        opts.hunk_filter,
        &all_files,
        active_snapshot,
    );
    let selected_indices = selection.indices;
    let changed_hunks = selection.changed_hunks;
    let selected_files = slice_selected_files(&all_files, &selected_indices);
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
    let owned_store = if shared_store.is_some() {
        None
    } else {
        open_cache_store(root, opts.cache_mode)
    };
    let active_store = shared_store.or(owned_store.as_ref());
    let engine_epoch = compute_engine_epoch(&config);
    let changed_set: Option<BTreeSet<&str>> = selection
        .companion_changed_files
        .as_ref()
        .map(|set| set.iter().map(String::as_str).collect());
    let workspace_files = if selected_files.is_empty() {
        WorkspaceFiles::Empty
    } else {
        WorkspaceFiles::HasSources
    };
    let scheduler = StepScheduler::from_env(opts.jobs);

    let CheckTrackResults {
        core: (core_out, core_stats),
        packs: pack_scans,
        companions: companion_findings,
        companion_statuses,
        telemetry,
    } = run_check_tracks(&CheckTrackInput {
        root,
        lang_filter: opts.lang_filter,
        config: &config,
        disabled: &disabled,
        enabled_packs: &enabled_packs,
        full_ctx: &full_ctx,
        selected_ctx: &selected_ctx,
        selected_indices: &selected_indices,
        companion_selection,
        effective_companion_mode,
        companion_fps: &companion_fps,
        cached_only_companions,
        changed_set: changed_set.as_ref(),
        untracked_scope: selection.untracked_scope,
        git_head: match active_snapshot {
            Some(snap) if snap.head.is_some() => GitHeadState::Present,
            Some(_) => GitHeadState::Absent,
            None => GitHeadState::Unknown,
        },
        workspace_files,
        active_store,
        engine_epoch: &engine_epoch,
        prune: prune_policy_for_check(opts),
        repo_level: repo_level_for_check(opts),
        scheduler,
    });

    let mut assumptions = CodeAssumptions::default();
    let mut cache_stats = core_stats;
    let mut raw_findings = core_out.findings;
    merge_pack_scan_results(
        pack_scans,
        &disabled,
        &mut cache_stats,
        &mut raw_findings,
        &mut assumptions,
    );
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

    persist_check_if_enabled(
        root,
        opts,
        active_store,
        &finalized.summary,
        &finalized.findings,
    );
    Ok(CheckReport {
        findings: finalized.findings,
        summary: finalized.summary,
        assumptions,
        cache_stats,
        skipped_preexisting_findings: finalized.skipped_preexisting_findings,
        scheduler: telemetry,
        companions: companion_statuses,
    })
}

fn capture_snapshot_if_needed(
    root: &Path,
    opts: &CheckOptions,
    shared: Option<&GitSnapshot>,
) -> Option<GitSnapshot> {
    let needs_hunks = opts.hunk_filter == HunkFilter::ChangedHunksOnly;
    let needs_status = opts.scope == ScanScope::ChangedOnly && opts.files.is_empty();
    if !needs_hunks && !needs_status {
        return None;
    }
    if let Some(snap) = shared
        && (!needs_hunks || snap.changed_hunks.is_some())
    {
        return None;
    }
    let diff_mode = if needs_hunks {
        GitDiffMode::WithHunks
    } else {
        GitDiffMode::StatusOnly
    };
    GitSnapshot::capture(root, diff_mode)
}

fn prepare_companion_run(
    root: &Path,
    all_files: &[ScannedFile],
    config: &RepoConfig,
    opts: &CheckOptions,
    disabled: &BTreeSet<&str>,
) -> (CompanionMask, CompanionMode, CompanionFingerprints) {
    let selection = CompanionMask::from_tool_filter(opts.tool_filter.as_deref());
    let effective_mode = if opts.companion_mode == CompanionMode::Skip || selection.is_empty() {
        CompanionMode::Skip
    } else {
        opts.companion_mode
    };
    let fps = if effective_mode == CompanionMode::Skip {
        CompanionFingerprints::default()
    } else {
        CompanionFingerprints::compute(
            root,
            all_files,
            config,
            opts.scope,
            opts.lang_filter,
            disabled,
            selection,
        )
    };
    (selection, effective_mode, fps)
}

fn slice_selected_files<'a>(
    all_files: &'a [ScannedFile],
    selected_indices: &[usize],
) -> Cow<'a, [ScannedFile]> {
    if selected_indices.len() == all_files.len() {
        Cow::Borrowed(all_files)
    } else {
        Cow::Owned(
            selected_indices
                .iter()
                .filter_map(|&i| all_files.get(i).cloned())
                .collect(),
        )
    }
}

fn prune_policy_for_check(opts: &CheckOptions) -> PrunePolicy {
    if opts.scope == ScanScope::FullRepo
        && opts.files.is_empty()
        && opts.lang_filter.is_none()
        && opts.hunk_filter == HunkFilter::AllLines
    {
        PrunePolicy::PruneDeleted
    } else {
        PrunePolicy::KeepExisting
    }
}

fn repo_level_for_check(opts: &CheckOptions) -> RepoLevelScope {
    if opts.files.is_empty() {
        RepoLevelScope::Run
    } else {
        RepoLevelScope::Skip
    }
}

fn persist_check_if_enabled(
    root: &Path,
    opts: &CheckOptions,
    active_store: Option<&SyncStore>,
    summary: &AuditSummary,
    findings: &[Finding],
) {
    if opts.cache_mode == CachePolicy::Auto
        && opts.files.is_empty()
        && opts.tool_filter.is_none()
        && !env_flag("NO_CACHE")
        && root.join(".git").exists()
    {
        persist_check_run(root, active_store, opts.scope, summary, findings);
    }
}

fn merge_pack_scan_results(
    pack_scans: Vec<(PackScan, CacheStats)>,
    disabled: &BTreeSet<&str>,
    cache_stats: &mut CacheStats,
    raw_findings: &mut Vec<Finding>,
    assumptions: &mut CodeAssumptions,
) {
    for (scan, pack_stats) in pack_scans {
        cache_stats.merge(pack_stats);
        raw_findings.extend(
            scan.findings
                .into_iter()
                .filter(|f| !disabled.contains(f.rule_id.as_str())),
        );
        crate::pack::merge_code_assumptions(assumptions, scan.assumptions);
    }
}

pub(crate) fn load_engine_config(root: &Path) -> Result<RepoConfig, String> {
    match load_repo_config(root) {
        Ok(cfg) => Ok(cfg),
        Err(err) => Err(err.to_string()),
    }
}

pub(crate) fn select_packs<'a>(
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
