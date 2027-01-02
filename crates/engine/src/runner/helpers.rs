//! File selection, git diff hunk filtering, waiver/ratchet finalization, and config exception helpers for `run_check`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use unsloppy_policy::reason::validate_reason;
use unsloppy_policy::waiver::{InlineWaiver, apply_waivers, load_project_waivers};
use unsloppy_scan::git_hunks::{FileChangedLines, git_changed_hunks};
use unsloppy_scan::git_snapshot::GitSnapshot;
use unsloppy_scan::walker::{ScannedFile, git_changed_files_detailed};
use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, Finding, Lang, Layer, RepoConfig, Severity, Waiver,
};

use crate::companion_findings::UntrackedScope;
use crate::pack::{HunkFilter, ScanScope};
use crate::step_exec::{compute_audit_score, evaluate_optional_baseline};

/// Normalizes an explicit repository-relative path filter (`./` stripped, `/` separators).
#[must_use]
pub(crate) fn normalize_filter_path(raw: &str) -> String {
    let normalized = raw.trim().replace('\\', "/");
    normalized
        .strip_prefix("./")
        .unwrap_or(&normalized)
        .to_owned()
}

/// Selected file indices for native D0 scanning together with optional hunk and companion filters.
pub(crate) struct CheckSelection {
    /// Indices into `all_files` scanned by native D0 rules (may include unmodified manifests for workspace context).
    pub(crate) indices: Vec<usize>,
    /// Optional git diff changed-line hunks when `HunkFilter::ChangedHunksOnly` is active.
    pub(crate) changed_hunks: Option<BTreeMap<String, FileChangedLines>>,
    /// True scoped changed/explicit paths without auto-injected unmodified manifests (`None` = full repo).
    pub(crate) companion_changed_files: Option<BTreeSet<String>>,
    /// Whether the scoped file set includes newly created untracked source files.
    pub(crate) untracked_scope: UntrackedScope,
}

/// Selects indices into `all` to scan according to `scope`, explicit `explicit_files`, and `hunk_filter`.
///
/// Keeping `all` intact allows per-file pack caches to hash consistent full-workspace topology
/// across `--changed`, explicit `files`, and full-repository runs, while keeping auto-injected
/// unmodified manifests out of `companion_changed_files`.
#[must_use]
pub(crate) fn select_check_indices(
    root: &Path,
    scope: ScanScope,
    explicit_files: &[String],
    hunk_filter: HunkFilter,
    all: &[ScannedFile],
    git_snapshot: Option<&GitSnapshot>,
) -> CheckSelection {
    let hunks = if hunk_filter == HunkFilter::ChangedHunksOnly {
        git_snapshot
            .and_then(|snap| snap.changed_hunks.clone())
            .or_else(|| git_changed_hunks(root))
    } else {
        None
    };

    if !explicit_files.is_empty() {
        let wanted: BTreeSet<String> = explicit_files
            .iter()
            .map(|p| normalize_filter_path(p))
            .filter(|p| !p.is_empty())
            .collect();
        let indices: Vec<usize> = all
            .iter()
            .enumerate()
            .filter_map(|(i, f)| wanted.contains(&f.rel_path).then_some(i))
            .collect();
        let companion_changed_files =
            Some(indices.iter().map(|&i| all[i].rel_path.clone()).collect());
        return CheckSelection {
            indices,
            changed_hunks: hunks,
            companion_changed_files,
            untracked_scope: UntrackedScope::IncludesUntracked,
        };
    }

    if scope == ScanScope::ChangedOnly {
        let Some(changed_info) = git_snapshot
            .map(|snap| snap.changed_files.clone())
            .or_else(|| git_changed_files_detailed(root))
        else {
            return CheckSelection {
                indices: (0..all.len()).collect(),
                changed_hunks: hunks,
                companion_changed_files: None,
                untracked_scope: UntrackedScope::TrackedOnly,
            };
        };
        let untracked_scope = if changed_info.untracked.iter().any(|p| p.ends_with(".rs")) {
            UntrackedScope::IncludesUntracked
        } else {
            UntrackedScope::TrackedOnly
        };
        let changed = changed_info.all;
        let indices = all
            .iter()
            .enumerate()
            .filter_map(|(i, f)| (changed.contains(&f.rel_path) || f.is_manifest).then_some(i))
            .collect();
        return CheckSelection {
            indices,
            changed_hunks: hunks,
            companion_changed_files: Some(changed),
            untracked_scope,
        };
    }

    if let Some(ref hunk_map) = hunks {
        let untracked_scope = if hunk_map
            .iter()
            .any(|(path, lines)| path.ends_with(".rs") && *lines == FileChangedLines::AllLines)
        {
            UntrackedScope::IncludesUntracked
        } else {
            UntrackedScope::TrackedOnly
        };
        let indices = all
            .iter()
            .enumerate()
            .filter_map(|(i, f)| hunk_map.contains_key(&f.rel_path).then_some(i))
            .collect();
        let companion_changed_files = Some(hunk_map.keys().cloned().collect());
        return CheckSelection {
            indices,
            changed_hunks: hunks,
            companion_changed_files,
            untracked_scope,
        };
    }

    CheckSelection {
        indices: (0..all.len()).collect(),
        changed_hunks: hunks,
        companion_changed_files: None,
        untracked_scope: UntrackedScope::TrackedOnly,
    }
}

/// Filters `findings` to lines touched by `hunks`, returning how many pre-existing findings were skipped.
#[must_use]
pub(crate) fn retain_changed_hunk_findings(
    findings: &mut Vec<Finding>,
    hunks: &BTreeMap<String, FileChangedLines>,
) -> usize {
    let before = findings.len();
    findings.retain(|f| {
        hunks
            .get(&f.file)
            .is_some_and(|changed| changed.contains_line(f.line))
    });
    before.saturating_sub(findings.len())
}

/// Inputs for finalizing raw check findings into waived, sorted findings and [`AuditSummary`].
pub(crate) struct FinalizeInput<'a> {
    pub(crate) root: &'a Path,
    pub(crate) config: &'a RepoConfig,
    pub(crate) inline_waivers: &'a [InlineWaiver],
    pub(crate) existing_files: &'a BTreeSet<String>,
    pub(crate) today_ymd: &'a str,
    pub(crate) files_scanned: usize,
    pub(crate) run_ratchet: RatchetScope,
    pub(crate) changed_hunks: Option<&'a BTreeMap<String, FileChangedLines>>,
    pub(crate) duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RatchetScope {
    Evaluate,
    Skip,
}

pub(crate) struct FinalizedCheck {
    pub(crate) findings: Vec<Finding>,
    pub(crate) summary: AuditSummary,
    pub(crate) skipped_preexisting_findings: usize,
}

/// Applies waivers, config exceptions, optional baseline ratchet, hunk filtering, sorting, and scoring.
pub(crate) fn finalize_check_findings(
    raw_findings: Vec<Finding>,
    assumptions: &mut CodeAssumptions,
    input: &FinalizeInput<'_>,
) -> Result<FinalizedCheck, String> {
    let (mut project_waivers, mut waiver_file_findings) = load_project_waivers(input.root);
    expand_config_exceptions(
        input.config,
        &mut project_waivers,
        &mut waiver_file_findings,
    );
    let waiver_outcome = apply_waivers(
        raw_findings,
        &project_waivers,
        input.inline_waivers,
        input.existing_files,
        input.today_ymd,
    );

    waiver_file_findings.extend(waiver_outcome.active_findings);
    let mut findings = waiver_file_findings;

    if input.run_ratchet == RatchetScope::Evaluate {
        let ratchet_regressions =
            evaluate_optional_baseline(input.root, &findings, input.existing_files)?;
        for reg in ratchet_regressions {
            findings.push(Finding {
                rule_id: "CORE_RATCHET_REGRESSION".to_string(),
                lang: Lang::Agnostic,
                layer: Layer::StaticD0,
                severity: Severity::Error,
                file: ".unsloppy/baseline.json".to_string(),
                line: 1,
                what: reg,
                why: "Debt ratchets prevent legacy violations from creeping back upward."
                    .to_string(),
                fix: "Fix the newly introduced violation instead of raising the baseline."
                    .to_string(),
                snippet: String::new(),
            });
        }
    }

    let skipped_preexisting_findings = match input.changed_hunks {
        Some(hunks) => retain_changed_hunk_findings(&mut findings, hunks),
        None => 0,
    };

    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });

    let (errors, warnings) = unsloppy_report::render::count_finding_severities(&findings);
    let score = compute_audit_score(errors, warnings, input.files_scanned);

    assumptions.waived_count = waiver_outcome.waived_count;
    assumptions.expired_waivers = waiver_outcome.expired_waivers;
    assumptions.project_waivers = waiver_outcome.active_project_waiver_labels;

    let summary = AuditSummary {
        files_scanned: input.files_scanned,
        errors,
        warnings,
        waived_count: waiver_outcome.waived_count,
        stale_waivers: waiver_outcome.stale_waivers,
        score,
        duration_ms: input.duration_ms,
    };

    Ok(FinalizedCheck {
        findings,
        summary,
        skipped_preexisting_findings,
    })
}

fn expand_config_exceptions(
    config: &RepoConfig,
    project_waivers: &mut Vec<Waiver>,
    waiver_file_findings: &mut Vec<Finding>,
) {
    for ex in &config.exceptions {
        if let Err(why) = validate_reason(&ex.reason) {
            waiver_file_findings.push(Finding {
                rule_id: "CORE_TRIVIAL_WAIVER".to_string(),
                lang: Lang::Agnostic,
                layer: Layer::StaticD0,
                severity: Severity::Error,
                file: "unsloppy.toml".to_string(),
                line: 1,
                what: format!(
                    "Config [[exceptions]] entry for '{}' has an insufficient reason: {why}",
                    ex.rule
                ),
                why: "Exceptions without concrete technical reasons weaken quality gates silently."
                    .to_string(),
                fix: format!(
                    "Update `reason` on the `[[exceptions]]` entry for '{}' in unsloppy.toml to state the real invariant (>= 12 chars).",
                    ex.rule
                ),
                snippet: format!("rule = \"{}\"", ex.rule),
            });
            continue;
        }
        for path_pat in &ex.paths {
            project_waivers.push(Waiver {
                rule: ex.rule.clone(),
                reason: ex.reason.clone(),
                file: Some(path_pat.clone()),
                added_at: "unsloppy.toml".to_string(),
                expires_on: ex.expires_on.clone(),
            });
        }
    }
}
