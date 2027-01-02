//! Optional external companion ingestion (`cargo-deslopfy`, `deslop-please`,
//! `tokensave`, and `anti-slop`) into `unsloppy`'s unified `Vec<Finding>` pipeline.

use std::collections::BTreeSet;
use std::path::Path;

use unsloppy_schema::config::env_flag;
use unsloppy_schema::types::{CompanionState, CompanionStatus, Finding, Lang, RepoConfig};
use unsloppy_store::SyncStore;

use crate::companion_antislop::collect_antislop_findings_batched;
use crate::companion_auditmysite::collect_cached_auditmysite_findings;
use crate::companion_cache::{CompanionFingerprints, load_companion_cache, save_companion_entries};
use crate::companion_deep_tools::collect_deep_companion_findings;
use crate::companion_deslop_please::collect_deslop_please_findings;
pub(crate) use crate::companion_filters::{GitHeadState, UntrackedScope};
use crate::companion_filters::{
    collect_deslopfy_findings, deslop_please_glob_filter, filter_and_dedup_findings,
    rust_eco_glob_filter,
};
use crate::companion_rust_ecosystem::collect_rust_ecosystem_findings;
use crate::companion_select::CompanionMask;
use crate::companion_tokensave::collect_tokensave_findings;
use crate::companion_ts_zizmor::{
    CompanionBatchOutcome, collect_ts_lint_findings, collect_zizmor_findings, ts_lint_glob_filter,
    zizmor_glob_filter,
};
use crate::companion_util::WorkspaceFiles;
use crate::pack::CompanionMode;
use crate::scheduler::{
    FileGlobFilter, ScheduledStep, SchedulerTelemetry, StepOutcome, StepScheduler,
};

/// Input bundle controlling optional external companion execution during `run_check`.
pub(crate) struct CompanionRequest<'a> {
    pub(crate) root: &'a Path,
    pub(crate) workspace_files: WorkspaceFiles,
    pub(crate) changed_files: Option<&'a BTreeSet<&'a str>>,
    pub(crate) untracked_scope: UntrackedScope,
    pub(crate) git_head: GitHeadState,
    pub(crate) config: &'a RepoConfig,
    pub(crate) lang_filter: Option<Lang>,
    pub(crate) disabled_rules: &'a BTreeSet<&'a str>,
    pub(crate) fingerprints: &'a CompanionFingerprints,
    pub(crate) mode: CompanionMode,
    pub(crate) selection: CompanionMask,
    pub(crate) cached_only_mask: CompanionMask,
    pub(crate) store: Option<&'a SyncStore>,
    pub(crate) scheduler: StepScheduler,
    pub(crate) ts_files: &'a [String],
    pub(crate) gha_files: &'a [String],
}

enum CompanionStepOutput {
    Cached {
        key: &'static str,
        display: String,
        state: CompanionState,
        fresh_fp: Option<String>,
        findings: Vec<Finding>,
        child: SchedulerTelemetry,
    },
    Direct {
        state: CompanionState,
        findings: Vec<Finding>,
    },
    Deep(Vec<Finding>),
}

#[must_use]
pub(crate) fn collect_companion_findings(
    req: &CompanionRequest<'_>,
) -> (Vec<Finding>, Vec<CompanionStatus>, SchedulerTelemetry) {
    if env_flag("SKIP_EXTERNAL_FINDINGS")
        || req.mode == CompanionMode::Skip
        || req.selection.is_empty()
    {
        return (Vec::new(), Vec::new(), SchedulerTelemetry::default());
    }
    let cached_only = req.mode == CompanionMode::CachedOnly;
    let cache_enabled = req.fingerprints.is_enabled();
    let cached = if cache_enabled {
        load_companion_cache(req.root, req.store)
    } else {
        std::collections::BTreeMap::new()
    };
    if cached_only && cached.is_empty() {
        return (Vec::new(), Vec::new(), SchedulerTelemetry::default());
    }
    let cache_ctx = CompanionCacheCtx {
        cached: &cached,
        cache_enabled,
        cached_only,
        cached_only_mask: req.cached_only_mask,
    };
    let scoped_list: Option<Vec<&str>> = req.changed_files.map(|set| set.iter().copied().collect());
    let (steps, labels) = build_companion_steps(req, &cache_ctx);
    let (outcomes, mut telemetry) = req.scheduler.execute(steps, scoped_list.as_deref());
    let (findings, statuses) = collect_companion_outcomes(req, outcomes, labels, &mut telemetry);
    let filtered = filter_and_dedup_findings(
        findings,
        req.disabled_rules,
        &req.config.exclude_dirs,
        req.lang_filter,
        req.changed_files,
    );
    (filtered, statuses, telemetry)
}

fn build_companion_steps<'a>(
    req: &'a CompanionRequest<'a>,
    cache_ctx: &'a CompanionCacheCtx<'a>,
) -> (
    Vec<ScheduledStep<'a, CompanionStepOutput>>,
    Vec<&'static str>,
) {
    let mut steps: Vec<ScheduledStep<'a, CompanionStepOutput>> = Vec::with_capacity(9);
    let mut labels: Vec<&'static str> = Vec::with_capacity(9);
    enqueue_rust_steps(req, cache_ctx, &mut steps, &mut labels);
    enqueue_workspace_steps(req, cache_ctx, &mut steps, &mut labels);
    (steps, labels)
}

fn enqueue_rust_steps<'a>(
    req: &'a CompanionRequest<'a>,
    cache_ctx: &'a CompanionCacheCtx<'a>,
    steps: &mut Vec<ScheduledStep<'a, CompanionStepOutput>>,
    labels: &mut Vec<&'static str>,
) {
    let rust_eligible = req.lang_filter.is_none() || req.lang_filter == Some(Lang::Rust);
    if req.selection.contains(CompanionMask::DESLOPFY) && rust_eligible {
        labels.push("deslopfy");
        steps.push(
            ScheduledStep::read_only("companion_deslopfy", move || {
                run_simple_cached(
                    cache_ctx,
                    "deslopfy",
                    &req.fingerprints.deslopfy,
                    CompanionMask::DESLOPFY,
                    || {
                        collect_deslopfy_findings(
                            req.root,
                            req.changed_files,
                            req.untracked_scope,
                            req.git_head,
                        )
                    },
                )
            })
            .with_glob_filter(FileGlobFilter::for_langs([Lang::Rust])),
        );
    }
    if req.selection.contains(CompanionMask::RUST_ECO) && rust_eligible {
        labels.push("rust_eco");
        steps.push(
            ScheduledStep::read_only("companion_rust_eco", move || {
                run_simple_cached(
                    cache_ctx,
                    "rust_eco",
                    &req.fingerprints.rust_eco,
                    CompanionMask::RUST_ECO,
                    || collect_rust_ecosystem_findings(req.root),
                )
            })
            .with_glob_filter(rust_eco_glob_filter()),
        );
    }
    if req.selection.contains(CompanionMask::DEEP)
        && !cache_ctx.cached_only
        && !req.cached_only_mask.contains(CompanionMask::DEEP)
    {
        labels.push("deep_tools");
        steps.push(
            ScheduledStep::cargo_build("companion_deep", move || {
                CompanionStepOutput::Deep(collect_deep_companion_findings(
                    req.root,
                    req.config.rust_min_coverage_lines,
                ))
            })
            .with_glob_filter(FileGlobFilter::for_langs([Lang::Rust])),
        );
    }
}

fn enqueue_workspace_steps<'a>(
    req: &'a CompanionRequest<'a>,
    cache_ctx: &'a CompanionCacheCtx<'a>,
    steps: &mut Vec<ScheduledStep<'a, CompanionStepOutput>>,
    labels: &mut Vec<&'static str>,
) {
    if req.selection.contains(CompanionMask::DESLOP_PLEASE) {
        labels.push("deslop-please");
        steps.push(
            ScheduledStep::read_only("companion_deslop_please", move || {
                run_simple_cached(
                    cache_ctx,
                    "deslop_please",
                    &req.fingerprints.deslop_please,
                    CompanionMask::DESLOP_PLEASE,
                    || {
                        collect_deslop_please_findings(
                            req.root,
                            req.lang_filter,
                            req.config,
                            req.disabled_rules,
                        )
                    },
                )
            })
            .with_glob_filter(deslop_please_glob_filter()),
        );
    }
    if req.selection.contains(CompanionMask::TOKENSAVE) {
        labels.push("tokensave");
        steps.push(ScheduledStep::read_only("companion_tokensave", move || {
            run_simple_cached(
                cache_ctx,
                "tokensave",
                &req.fingerprints.tokensave,
                CompanionMask::TOKENSAVE,
                || collect_tokensave_findings(req.root, req.workspace_files),
            )
        }));
    }
    if req.selection.contains(CompanionMask::ANTISLOP) {
        labels.push("antislop");
        steps.push(ScheduledStep::read_only("companion_antislop", move || {
            run_outcome_cached(
                cache_ctx,
                "antislop",
                "antislop",
                &req.fingerprints.antislop,
                CompanionMask::ANTISLOP,
                || {
                    let (findings, telemetry) =
                        collect_antislop_findings_batched(req.root, req.scheduler);
                    CompanionBatchOutcome {
                        tool_name: "antislop".to_string(),
                        findings,
                        state: CompanionState::Ran,
                        telemetry,
                    }
                },
            )
        }));
    }
    if req.selection.contains(CompanionMask::TS_LINT)
        && (req.lang_filter.is_none() || req.lang_filter == Some(Lang::TypeScript))
    {
        labels.push("oxlint/biome");
        steps.push(
            ScheduledStep::read_only("companion_ts_lint", move || {
                run_outcome_cached(
                    cache_ctx,
                    "ts_lint",
                    "oxlint/biome",
                    &req.fingerprints.ts_lint,
                    CompanionMask::TS_LINT,
                    || collect_ts_lint_findings(req.root, req.ts_files, req.scheduler),
                )
            })
            .with_glob_filter(ts_lint_glob_filter()),
        );
    }
    if req.selection.contains(CompanionMask::ZIZMOR) {
        labels.push("zizmor");
        steps.push(
            ScheduledStep::read_only("companion_zizmor", move || {
                run_outcome_cached(
                    cache_ctx,
                    "zizmor",
                    "zizmor",
                    &req.fingerprints.zizmor,
                    CompanionMask::ZIZMOR,
                    || collect_zizmor_findings(req.root, req.gha_files),
                )
            })
            .with_glob_filter(zizmor_glob_filter()),
        );
    }
    if req.selection.contains(CompanionMask::AUDITMYSITE)
        && !req.cached_only_mask.contains(CompanionMask::AUDITMYSITE)
    {
        labels.push("auditmysite");
        steps.push(ScheduledStep::read_only(
            "companion_auditmysite",
            move || {
                let (findings, state) = collect_cached_auditmysite_findings(req.root, req.config);
                CompanionStepOutput::Direct { state, findings }
            },
        ));
    }
}

fn collect_companion_outcomes(
    req: &CompanionRequest<'_>,
    outcomes: Vec<StepOutcome<CompanionStepOutput>>,
    labels: Vec<&'static str>,
    telemetry: &mut SchedulerTelemetry,
) -> (Vec<Finding>, Vec<CompanionStatus>) {
    let mut cached_batches: Vec<(&'static str, Option<String>, Vec<Finding>)> = Vec::new();
    let mut deep_findings = Vec::new();
    let mut statuses = Vec::with_capacity(outcomes.len());
    let mut child_telemetries = Vec::new();
    for (outcome, label) in outcomes.into_iter().zip(labels) {
        match outcome {
            StepOutcome::Executed(CompanionStepOutput::Cached {
                key,
                display,
                state,
                fresh_fp,
                findings,
                child,
            }) => {
                statuses.push(CompanionStatus {
                    name: display,
                    state,
                });
                if child.executed_steps > 0 {
                    child_telemetries.push(child);
                }
                cached_batches.push((key, fresh_fp, findings));
            }
            StepOutcome::Executed(CompanionStepOutput::Direct { state, findings }) => {
                statuses.push(CompanionStatus {
                    name: label.to_string(),
                    state,
                });
                deep_findings.extend(findings);
            }
            StepOutcome::Executed(CompanionStepOutput::Deep(items)) => {
                statuses.push(CompanionStatus {
                    name: label.to_string(),
                    state: CompanionState::Ran,
                });
                deep_findings.extend(items);
            }
            StepOutcome::Skipped { reason } => {
                let short = if reason.contains("glob") {
                    "no matching files".to_string()
                } else {
                    reason
                };
                statuses.push(CompanionStatus {
                    name: label.to_string(),
                    state: CompanionState::Skipped { reason: short },
                });
            }
        }
    }
    for child in child_telemetries {
        telemetry.merge_child(child);
    }
    if req.fingerprints.is_enabled() {
        let to_save: Vec<(&str, &str, &[Finding])> = cached_batches
            .iter()
            .filter_map(|(key, fresh_fp, batch)| {
                fresh_fp.as_deref().map(|fp| (*key, fp, batch.as_slice()))
            })
            .collect();
        save_companion_entries(req.root, req.store, &to_save);
    }
    let mut findings = Vec::new();
    for (_, _, batch) in cached_batches {
        findings.extend(batch);
    }
    findings.extend(deep_findings);
    (findings, statuses)
}

struct CompanionCacheCtx<'a> {
    cached: &'a std::collections::BTreeMap<String, (String, Vec<Finding>)>,
    cache_enabled: bool,
    cached_only: bool,
    cached_only_mask: CompanionMask,
}

fn run_simple_cached(
    ctx: &CompanionCacheCtx<'_>,
    key: &'static str,
    fp: &str,
    mask: CompanionMask,
    collect: impl FnOnce() -> Vec<Finding>,
) -> CompanionStepOutput {
    run_outcome_cached(ctx, key, key, fp, mask, || CompanionBatchOutcome {
        tool_name: key.to_string(),
        findings: collect(),
        state: CompanionState::Ran,
        telemetry: SchedulerTelemetry::default(),
    })
}

fn run_outcome_cached(
    ctx: &CompanionCacheCtx<'_>,
    key: &'static str,
    default_name: &str,
    fp: &str,
    mask: CompanionMask,
    collect: impl FnOnce() -> CompanionBatchOutcome,
) -> CompanionStepOutput {
    if ctx.cache_enabled
        && !fp.is_empty()
        && let Some((saved_fp, items)) = ctx.cached.get(key)
        && saved_fp == fp
    {
        return CompanionStepOutput::Cached {
            key,
            display: default_name.to_string(),
            state: CompanionState::Cached,
            fresh_fp: None,
            findings: items.clone(),
            child: SchedulerTelemetry::default(),
        };
    }
    if ctx.cached_only || ctx.cached_only_mask.contains(mask) {
        let reason = if ctx.cached_only_mask.contains(mask) {
            "covered by D1 gate phase"
        } else {
            "cached-only mode"
        };
        return CompanionStepOutput::Cached {
            key,
            display: default_name.to_string(),
            state: CompanionState::Skipped {
                reason: reason.to_string(),
            },
            fresh_fp: None,
            findings: Vec::new(),
            child: SchedulerTelemetry::default(),
        };
    }
    let out = collect();
    let fresh_fp = (ctx.cache_enabled && out.state == CompanionState::Ran).then(|| fp.to_owned());
    CompanionStepOutput::Cached {
        key,
        display: out.tool_name,
        state: out.state,
        fresh_fp,
        findings: out.findings,
        child: out.telemetry,
    }
}

#[cfg(test)]
mod tests;
