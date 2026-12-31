//! Top-level workflows for `check`, `gate`, `doctor`, and `init`.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::time::Instant;

use unsloppy_scan::walker::{ScannedFile, discover_files};
use unsloppy_schema::config::{env_flag, load_repo_config};
use unsloppy_schema::time::{now_utc_iso8601, today_ymd};
use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, Finding, Lang, Phase, RepoConfig, Status, StepResult,
    StrictMode, VerificationReceipt,
};
use unsloppy_store::SyncStore;
use unsloppy_sys::atomic_write;

use crate::check_helpers::{
    FinalizeInput, RatchetScope, finalize_check_findings, select_check_indices,
};
use crate::companion_cache::{CompanionFingerprints, persist_check_run};
use crate::companion_findings::{CompanionRequest, collect_companion_findings};
use crate::companion_select::CompanionMask;
use crate::companion_util::WorkspaceFiles;
pub use crate::gate_runner::run_gate;
pub use crate::native_cache::{CachePolicy, CacheStats};
use crate::native_cache::{
    PrunePolicy, RepoLevelScope, compute_engine_epoch, open_cache_store, scan_core_cached,
    scan_pack_cached,
};
pub use crate::pack::{CompanionMode, HunkFilter, ScanScope};
use crate::pack::{
    DoctorCheck, FailFastMode, InitAction, InitExecutable, LanguagePack, PackScan, ScanContext,
};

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
    run_check_internal(root, opts, packs, CompanionMask::NONE, None)
}

pub(crate) fn run_check_internal(
    root: &Path,
    opts: &CheckOptions,
    packs: &[&dyn LanguagePack],
    cached_only_companions: CompanionMask,
    shared_store: Option<&SyncStore>,
) -> Result<CheckReport, String> {
    let start = Instant::now();
    let config = load_engine_config(root)?;
    let all_files = discover_files(root, &config);
    let existing_files: BTreeSet<String> = all_files.iter().map(|f| f.rel_path.clone()).collect();
    let disabled: BTreeSet<&str> = config.disabled_rules.iter().map(String::as_str).collect();
    let companion_selection = CompanionMask::from_tool_filter(opts.tool_filter.as_deref());
    let effective_companion_mode =
        if opts.companion_mode == CompanionMode::Skip || companion_selection.is_empty() {
            CompanionMode::Skip
        } else {
            opts.companion_mode
        };
    let companion_fps = if effective_companion_mode == CompanionMode::Skip {
        CompanionFingerprints::default()
    } else {
        CompanionFingerprints::compute(
            root,
            &all_files,
            &config,
            opts.scope,
            opts.lang_filter,
            &disabled,
            companion_selection,
        )
    };

    let selection =
        select_check_indices(root, opts.scope, &opts.files, opts.hunk_filter, &all_files);
    let selected_indices = selection.indices;
    let changed_hunks = selection.changed_hunks;
    let selected_files: Cow<'_, [ScannedFile]> = if selected_indices.len() == all_files.len() {
        Cow::Borrowed(&all_files)
    } else {
        Cow::Owned(
            selected_indices
                .iter()
                .map(|&i| all_files[i].clone())
                .collect(),
        )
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

    let owned_store = if shared_store.is_some() {
        None
    } else {
        open_cache_store(root, opts.cache_mode)
    };
    let active_store = shared_store.or(owned_store.as_ref());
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
    let changed_set: Option<BTreeSet<&str>> = selection
        .companion_changed_files
        .as_ref()
        .map(|set| set.iter().map(String::as_str).collect());

    let ((core_out, core_stats), pack_scans, companion_findings) = std::thread::scope(|scope| {
        let h_comp = (effective_companion_mode != CompanionMode::Skip).then(|| {
            let comp_req = CompanionRequest {
                root,
                workspace_files,
                changed_files: changed_set.as_ref(),
                config: &config,
                lang_filter: opts.lang_filter,
                disabled_rules: &disabled,
                fingerprints: &companion_fps,
                mode: effective_companion_mode,
                selection: companion_selection,
                cached_only_mask: cached_only_companions,
                store: active_store,
            };
            scope.spawn(move || collect_companion_findings(&comp_req))
        });
        let h_core = scope.spawn(|| {
            scan_core_cached(
                &selected_ctx,
                opts.lang_filter,
                active_store,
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
                        active_store,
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
        let comp_res = h_comp
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        (core_res, scans, comp_res)
    });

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

    if opts.cache_mode == CachePolicy::Auto
        && opts.files.is_empty()
        && opts.tool_filter.is_none()
        && !env_flag("NO_CACHE")
        && root.join(".git").exists()
    {
        persist_check_run(
            root,
            active_store,
            opts.scope,
            &finalized.summary,
            &finalized.findings,
        );
    }

    Ok(CheckReport {
        findings: finalized.findings,
        summary: finalized.summary,
        assumptions,
        cache_stats,
        skipped_preexisting_findings: finalized.skipped_preexisting_findings,
    })
}

/// Runs environment and toolchain diagnostic probes concurrently via `std::thread::scope`.
#[must_use]
pub fn run_doctor(root: &Path, packs: &[&dyn LanguagePack]) -> Vec<DoctorCheck> {
    let config = load_repo_config(root).unwrap_or_default();
    let enabled = select_packs(root, &config, None, packs);
    let mut all_checks = Vec::new();
    std::thread::scope(|scope| {
        let h_comp = scope.spawn(|| crate::doctor_companions::probe_companions(root));
        let handles: Vec<_> = enabled
            .iter()
            .map(|pack| scope.spawn(move || pack.doctor_probes(root)))
            .collect();
        for handle in handles {
            if let Ok(list) = handle.join() {
                all_checks.extend(list);
            }
        }
        if let Ok(comp) = h_comp.join() {
            all_checks.extend(comp);
        }
    });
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
