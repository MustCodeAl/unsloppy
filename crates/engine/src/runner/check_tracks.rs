//! Parallel check-track scheduling coordinating core D0 scanning, language packs, and companions.

use std::collections::BTreeSet;
use std::path::Path;

use unsloppy_scan::rules::CoreScanOutput;
use unsloppy_schema::types::{Finding, Lang, RepoConfig};
use unsloppy_store::SyncStore;

use crate::companion_cache::CompanionFingerprints;
use crate::companion_findings::{
    CompanionRequest, GitHeadState, UntrackedScope, collect_companion_findings,
};
use crate::companion_select::CompanionMask;
use crate::companion_ts_zizmor::{is_gha_workflow_path, is_ts_js_lint_path};
use crate::companion_util::WorkspaceFiles;
use crate::native_cache::{
    CacheStats, PrunePolicy, RepoLevelScope, scan_core_cached, scan_pack_cached,
};
use crate::pack::{CompanionMode, LanguagePack, PackScan, ScanContext};
use crate::scheduler::{
    FileGlobFilter, ScheduledStep, SchedulerTelemetry, StepOutcome, StepScheduler,
};

pub(crate) struct CheckTrackInput<'a> {
    pub(crate) root: &'a Path,
    pub(crate) lang_filter: Option<Lang>,
    pub(crate) config: &'a RepoConfig,
    pub(crate) disabled: &'a BTreeSet<&'a str>,
    pub(crate) enabled_packs: &'a [&'a dyn LanguagePack],
    pub(crate) full_ctx: &'a ScanContext<'a>,
    pub(crate) selected_ctx: &'a ScanContext<'a>,
    pub(crate) selected_indices: &'a [usize],
    pub(crate) companion_selection: CompanionMask,
    pub(crate) effective_companion_mode: CompanionMode,
    pub(crate) companion_fps: &'a CompanionFingerprints,
    pub(crate) cached_only_companions: CompanionMask,
    pub(crate) changed_set: Option<&'a BTreeSet<&'a str>>,
    pub(crate) untracked_scope: UntrackedScope,
    pub(crate) git_head: GitHeadState,
    pub(crate) workspace_files: WorkspaceFiles,
    pub(crate) active_store: Option<&'a SyncStore>,
    pub(crate) engine_epoch: &'a str,
    pub(crate) prune: PrunePolicy,
    pub(crate) repo_level: RepoLevelScope,
    pub(crate) scheduler: StepScheduler,
}

pub(crate) struct CheckTrackResults {
    pub(crate) core: (CoreScanOutput, CacheStats),
    pub(crate) packs: Vec<(PackScan, CacheStats)>,
    pub(crate) companions: Vec<Finding>,
    pub(crate) companion_statuses: Vec<unsloppy_schema::types::CompanionStatus>,
    pub(crate) telemetry: SchedulerTelemetry,
}

enum TrackOutput {
    Core((CoreScanOutput, CacheStats)),
    Pack((PackScan, CacheStats)),
    Companions(
        (
            Vec<Finding>,
            Vec<unsloppy_schema::types::CompanionStatus>,
            SchedulerTelemetry,
        ),
    ),
}

pub(crate) fn run_check_tracks(input: &CheckTrackInput<'_>) -> CheckTrackResults {
    let scoped_list: Option<Vec<&str>> = input.changed_set.map(|set| set.iter().copied().collect());
    let scoped_files = scoped_list.as_deref();
    let ts_files: Vec<String> = input
        .selected_ctx
        .files
        .iter()
        .filter(|f| is_ts_js_lint_path(&f.rel_path))
        .map(|f| f.rel_path.clone())
        .collect();
    let gha_files: Vec<String> = input
        .selected_ctx
        .files
        .iter()
        .filter(|f| is_gha_workflow_path(&f.rel_path))
        .map(|f| f.rel_path.clone())
        .collect();

    let mut steps: Vec<ScheduledStep<'_, TrackOutput>> =
        Vec::with_capacity(input.enabled_packs.len() + 2);

    if input.effective_companion_mode != CompanionMode::Skip {
        let comp_req = CompanionRequest {
            root: input.root,
            workspace_files: input.workspace_files,
            changed_files: input.changed_set,
            untracked_scope: input.untracked_scope,
            git_head: input.git_head,
            config: input.config,
            lang_filter: input.lang_filter,
            disabled_rules: input.disabled,
            fingerprints: input.companion_fps,
            mode: input.effective_companion_mode,
            selection: input.companion_selection,
            cached_only_mask: input.cached_only_companions,
            store: input.active_store,
            scheduler: input.scheduler,
            ts_files: &ts_files,
            gha_files: &gha_files,
        };
        steps.push(ScheduledStep::read_only("companions", move || {
            TrackOutput::Companions(collect_companion_findings(&comp_req))
        }));
    }

    steps.push(ScheduledStep::read_only("core_d0", || {
        TrackOutput::Core(scan_core_cached(
            input.selected_ctx,
            input.lang_filter,
            input.active_store,
            input.engine_epoch,
            input.prune,
            input.repo_level,
        ))
    }));

    for &pack in input.enabled_packs {
        let step_name = format!("pack_{}", pack.lang().as_str());
        let step = ScheduledStep::read_only(step_name, move || {
            TrackOutput::Pack(scan_pack_cached(
                pack,
                input.full_ctx,
                input.selected_ctx,
                input.selected_indices,
                input.active_store,
                input.engine_epoch,
                input.prune,
            ))
        })
        .with_glob_filter(FileGlobFilter::for_langs([pack.lang()]));
        steps.push(step);
    }

    let (outcomes, mut telemetry) = input.scheduler.execute(steps, scoped_files);
    let mut core_res = (CoreScanOutput::default(), CacheStats::default());
    let mut pack_scans = Vec::with_capacity(input.enabled_packs.len());
    let mut companion_findings = Vec::new();
    let mut companion_statuses = Vec::new();
    let mut child_telemetries = Vec::new();

    for outcome in outcomes {
        if let StepOutcome::Executed(value) = outcome {
            match value {
                TrackOutput::Core(core) => core_res = core,
                TrackOutput::Pack(scan) => pack_scans.push(scan),
                TrackOutput::Companions((findings, statuses, child_tel)) => {
                    companion_findings = findings;
                    companion_statuses = statuses;
                    child_telemetries.push(child_tel);
                }
            }
        }
    }

    for child in child_telemetries {
        telemetry.merge_child(child);
    }

    CheckTrackResults {
        core: core_res,
        packs: pack_scans,
        companions: companion_findings,
        companion_statuses,
        telemetry,
    }
}
