//! Turso run history and latest-run delta inspection for the `unsloppy_history` MCP tool.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use serde_json::{Map, Value, json};
use unsloppy_schema::types::Finding;
use unsloppy_store::{StoredRun, SyncStore, UnsloppyStore, repo_db_path};

use crate::params::HistoryParams;
use crate::tools_extra::ToolCallResult;

const DEFAULT_HISTORY_LIMIT: usize = 10;
const MAX_HISTORY_LIMIT: usize = 50;
const MAX_DIFF_FINDINGS: usize = 10_000;
const MAX_TEXT_DIFF_ITEMS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StorePresence {
    Missing,
    Present,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffLatestMode {
    Skip,
    Compute,
}

struct RunDiffInput<'a> {
    previous: &'a StoredRun,
    latest: &'a StoredRun,
    previous_findings: &'a [Finding],
    latest_findings: &'a [Finding],
}

/// Synchronous `unsloppy_history` handler for [`crate::tools::execute_tool`].
pub(crate) fn run_history_tool(root: &Path, params: &HistoryParams) -> ToolCallResult {
    let limit = clamp_limit(params.limit);
    let diff_mode = if params.diff_latest {
        DiffLatestMode::Compute
    } else {
        DiffLatestMode::Skip
    };
    let db_path = repo_db_path(root);
    if !db_path.is_file() {
        return build_history_result(StorePresence::Missing, &[], None);
    }
    let store = match SyncStore::open_for_repo(root) {
        Ok(s) => s,
        Err(err) => return err_out(format!("Failed opening unsloppy history store: {err}")),
    };
    let runs = match store.recent_runs(limit) {
        Ok(r) => r,
        Err(err) => return err_out(format!("Failed querying recent verification runs: {err}")),
    };
    if diff_mode == DiffLatestMode::Compute && runs.len() >= 2 {
        let latest_findings = match store.findings_for_run(runs[0].id, MAX_DIFF_FINDINGS) {
            Ok(f) => f,
            Err(err) => {
                return err_out(format!("Failed loading latest run findings: {err}"));
            }
        };
        let previous_findings = match store.findings_for_run(runs[1].id, MAX_DIFF_FINDINGS) {
            Ok(f) => f,
            Err(err) => {
                return err_out(format!("Failed loading previous run findings: {err}"));
            }
        };
        let diff_in = RunDiffInput {
            previous: &runs[1],
            latest: &runs[0],
            previous_findings: &previous_findings,
            latest_findings: &latest_findings,
        };
        return build_history_result(StorePresence::Present, &runs, Some(&diff_in));
    }
    build_history_result(StorePresence::Present, &runs, None)
}

/// Async `unsloppy_history` handler for the `rmcp` server (queries Turso directly on Tokio).
pub(crate) async fn run_history_tool_async(root: &Path, params: HistoryParams) -> ToolCallResult {
    let limit = clamp_limit(params.limit);
    let diff_mode = if params.diff_latest {
        DiffLatestMode::Compute
    } else {
        DiffLatestMode::Skip
    };
    let db_path = repo_db_path(root);
    let exists = tokio::fs::metadata(&db_path)
        .await
        .is_ok_and(|meta| meta.is_file());
    if !exists {
        return build_history_result(StorePresence::Missing, &[], None);
    }
    let store = match UnsloppyStore::open_for_repo(root).await {
        Ok(s) => s,
        Err(err) => return err_out(format!("Failed opening unsloppy history store: {err}")),
    };
    let runs = match store.recent_runs(limit).await {
        Ok(r) => r,
        Err(err) => return err_out(format!("Failed querying recent verification runs: {err}")),
    };
    if diff_mode == DiffLatestMode::Compute && runs.len() >= 2 {
        let latest_findings = match store.findings_for_run(runs[0].id, MAX_DIFF_FINDINGS).await {
            Ok(f) => f,
            Err(err) => {
                return err_out(format!("Failed loading latest run findings: {err}"));
            }
        };
        let previous_findings = match store.findings_for_run(runs[1].id, MAX_DIFF_FINDINGS).await {
            Ok(f) => f,
            Err(err) => {
                return err_out(format!("Failed loading previous run findings: {err}"));
            }
        };
        let diff_in = RunDiffInput {
            previous: &runs[1],
            latest: &runs[0],
            previous_findings: &previous_findings,
            latest_findings: &latest_findings,
        };
        return build_history_result(StorePresence::Present, &runs, Some(&diff_in));
    }
    build_history_result(StorePresence::Present, &runs, None)
}

fn clamp_limit(raw: Option<usize>) -> usize {
    raw.unwrap_or(DEFAULT_HISTORY_LIMIT)
        .clamp(1, MAX_HISTORY_LIMIT)
}

fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn format_signed(delta: i64) -> String {
    if delta > 0 {
        format!("+{delta}")
    } else {
        delta.to_string()
    }
}

fn run_to_json(run: &StoredRun) -> Value {
    json!({
        "id": run.id,
        "created_at": run.created_at,
        "scope": run.scope,
        "verdict": run.verdict,
        "score": run.score,
        "errors": run.errors,
        "warnings": run.warnings,
        "waived": run.waived,
        "files_scanned": run.files_scanned,
        "duration_ms": run.duration_ms,
        "git_sha": run.git_sha,
        "tainted": run.tainted,
        "has_receipt": run.receipt_json.is_some(),
    })
}

fn finding_brief_json(finding: &Finding) -> Value {
    json!({
        "rule_id": finding.rule_id,
        "severity": finding.severity.as_str(),
        "file": finding.file,
        "line": finding.line,
        "what": finding.what,
        "snippet": finding.snippet,
    })
}

type FindingKey<'a> = (&'a str, &'a str, usize, &'a str);

fn finding_key(finding: &Finding) -> FindingKey<'_> {
    (
        finding.rule_id.as_str(),
        finding.file.as_str(),
        finding.line,
        finding.snippet.as_str(),
    )
}

fn diff_finding_lists<'a>(
    previous: &'a [Finding],
    latest: &'a [Finding],
) -> (Vec<&'a Finding>, Vec<&'a Finding>) {
    let mut latest_counts: BTreeMap<FindingKey<'a>, usize> = BTreeMap::new();
    for finding in latest {
        *latest_counts.entry(finding_key(finding)).or_insert(0) += 1;
    }
    let mut fixed = Vec::new();
    for finding in previous {
        let key = finding_key(finding);
        if let Some(cnt) = latest_counts.get_mut(&key)
            && *cnt > 0
        {
            *cnt -= 1;
        } else {
            fixed.push(finding);
        }
    }

    let mut prev_counts: BTreeMap<FindingKey<'a>, usize> = BTreeMap::new();
    for finding in previous {
        *prev_counts.entry(finding_key(finding)).or_insert(0) += 1;
    }
    let mut introduced = Vec::new();
    for finding in latest {
        let key = finding_key(finding);
        if let Some(cnt) = prev_counts.get_mut(&key)
            && *cnt > 0
        {
            *cnt -= 1;
        } else {
            introduced.push(finding);
        }
    }

    let cmp_findings = |a: &&Finding, b: &&Finding| {
        (a.file.as_str(), a.line, a.rule_id.as_str()).cmp(&(
            b.file.as_str(),
            b.line,
            b.rule_id.as_str(),
        ))
    };
    fixed.sort_by(cmp_findings);
    introduced.sort_by(cmp_findings);
    (fixed, introduced)
}

fn build_history_result(
    presence: StorePresence,
    runs: &[StoredRun],
    diff_in: Option<&RunDiffInput<'_>>,
) -> ToolCallResult {
    let store_exists = presence == StorePresence::Present;
    if !store_exists || runs.is_empty() {
        return ToolCallResult {
            text: "History: 0 runs recorded yet. Run `unsloppy_check` or `unsloppy_gate` first."
                .to_owned(),
            is_error: false,
            structured: Some(json!({
                "store_exists": store_exists,
                "total_returned": 0,
                "runs": [],
            })),
        };
    }

    let mut text = String::new();
    let latest = &runs[0];
    let _ = writeln!(
        text,
        "History: {} run(s) (latest #{} {} {} score:{}/100 {}E {}W {}ms)",
        runs.len(),
        latest.id,
        latest.scope,
        latest.verdict,
        latest.score,
        latest.errors,
        latest.warnings,
        latest.duration_ms
    );
    for run in runs {
        let _ = writeln!(
            text,
            "  #{} {} [{}] {} score:{}/100 {}E {}W {} files {}ms",
            run.id,
            run.created_at,
            run.scope,
            run.verdict,
            run.score,
            run.errors,
            run.warnings,
            run.files_scanned,
            run.duration_ms
        );
    }

    let mut root_obj = Map::new();
    root_obj.insert("store_exists".to_owned(), json!(true));
    root_obj.insert("total_returned".to_owned(), json!(runs.len()));
    root_obj.insert(
        "runs".to_owned(),
        Value::Array(runs.iter().map(run_to_json).collect()),
    );

    if let Some(d) = diff_in {
        let score_delta = i64::from(d.latest.score) - i64::from(d.previous.score);
        let errors_delta = usize_to_i64(d.latest.errors) - usize_to_i64(d.previous.errors);
        let warnings_delta = usize_to_i64(d.latest.warnings) - usize_to_i64(d.previous.warnings);
        let (fixed, introduced) = diff_finding_lists(d.previous_findings, d.latest_findings);

        let _ = writeln!(
            text,
            "Diff (#{} -> #{}): score {}, errors {}, warnings {}, fixed {}, introduced {}",
            d.previous.id,
            d.latest.id,
            format_signed(score_delta),
            format_signed(errors_delta),
            format_signed(warnings_delta),
            fixed.len(),
            introduced.len()
        );
        for f in fixed.iter().take(MAX_TEXT_DIFF_ITEMS) {
            let _ = writeln!(text, "  - FIXED [{}] {}:{}", f.rule_id, f.file, f.line);
        }
        for f in introduced.iter().take(MAX_TEXT_DIFF_ITEMS) {
            let _ = writeln!(text, "  + NEW [{}] {}:{}", f.rule_id, f.file, f.line);
        }

        root_obj.insert(
            "diff".to_owned(),
            json!({
                "previous_run_id": d.previous.id,
                "latest_run_id": d.latest.id,
                "previous_scope": d.previous.scope,
                "latest_scope": d.latest.scope,
                "score_delta": score_delta,
                "errors_delta": errors_delta,
                "warnings_delta": warnings_delta,
                "fixed_count": fixed.len(),
                "introduced_count": introduced.len(),
                "fixed": fixed.iter().map(|f| finding_brief_json(f)).collect::<Vec<_>>(),
                "introduced": introduced.iter().map(|f| finding_brief_json(f)).collect::<Vec<_>>(),
            }),
        );
    }

    ToolCallResult {
        text: text.trim_end().to_owned(),
        is_error: false,
        structured: Some(Value::Object(root_obj)),
    }
}

fn err_out(msg: String) -> ToolCallResult {
    ToolCallResult {
        text: msg,
        is_error: true,
        structured: None,
    }
}
