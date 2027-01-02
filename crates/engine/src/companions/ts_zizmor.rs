//! Fast static TypeScript/JavaScript (`oxlint` / `biome`) and GitHub Actions (`zizmor`)
//! companion collectors for `unsloppy check`, plus structured JSON diagnostic parsers.

use std::path::Path;

use serde_json::Value;
use unsloppy_schema::types::{CompanionState, Finding, Lang, Layer};
use unsloppy_sys::{binary_exists_on_path, probe_tool, run_command_bounded};

use crate::companion_util::{
    companion_fix, companion_why, first_str, normalize_path, normalize_rule_id, parse_json_value,
    parse_severity, run_nonempty_stdout,
};
use crate::scheduler::{FileGlobFilter, SchedulerTelemetry, StepScheduler};
use crate::step_exec::repo_has_gha_workflows;

const TS_LINT_TIMEOUT_MS: u64 = 20_000;
const TS_LINT_MIN_BATCH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TsLinter {
    Oxlint(String),
    Biome(String),
}

pub(crate) struct CompanionBatchOutcome {
    pub(crate) tool_name: String,
    pub(crate) findings: Vec<Finding>,
    pub(crate) state: CompanionState,
    pub(crate) telemetry: SchedulerTelemetry,
}

#[must_use]
pub(crate) fn is_ts_js_lint_path(rel_path: &str) -> bool {
    let name = rel_path.rsplit_once('/').map_or(rel_path, |(_, n)| n);
    matches!(
        name.rsplit_once('.').map(|(_, ext)| ext),
        Some("ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs")
    )
}

#[must_use]
pub(crate) fn is_gha_workflow_path(rel_path: &str) -> bool {
    rel_path.starts_with(".github/workflows/")
        && (rel_path.ends_with(".yml") || rel_path.ends_with(".yaml"))
}

#[must_use]
pub(crate) fn ts_lint_glob_filter() -> FileGlobFilter {
    FileGlobFilter {
        langs: vec![Lang::TypeScript],
        globs: vec![
            "**/*.js".to_string(),
            "**/*.jsx".to_string(),
            "**/*.mjs".to_string(),
            "**/*.cjs".to_string(),
        ],
    }
}

#[must_use]
pub(crate) fn zizmor_glob_filter() -> FileGlobFilter {
    FileGlobFilter::for_globs([".github/workflows/*.yml", ".github/workflows/*.yaml"])
}

#[must_use]
pub(crate) fn resolve_ts_linter(root: &Path) -> Option<TsLinter> {
    if let Some(bin) = resolve_ts_bin(root, "oxlint") {
        return Some(TsLinter::Oxlint(bin));
    }
    if let Some(bin) = resolve_ts_bin(root, "biome") {
        return Some(TsLinter::Biome(bin));
    }
    None
}

fn resolve_ts_bin(root: &Path, name: &str) -> Option<String> {
    if binary_exists_on_path(name) && probe_tool(name, "--version", root).is_some() {
        return Some(name.to_string());
    }
    let local = root.join("node_modules/.bin").join(name);
    if local.is_file() {
        let path_str = local.to_string_lossy().to_string();
        if probe_tool(&path_str, "--version", root).is_some() {
            return Some(path_str);
        }
    }
    None
}

#[must_use]
pub(crate) fn collect_ts_lint_findings(
    root: &Path,
    ts_files: &[String],
    scheduler: StepScheduler,
) -> CompanionBatchOutcome {
    let existing: Vec<String> = ts_files
        .iter()
        .filter(|rel| is_ts_js_lint_path(rel) && root.join(rel).is_file())
        .cloned()
        .collect();
    if existing.is_empty() {
        return CompanionBatchOutcome {
            tool_name: "oxlint/biome".to_string(),
            findings: Vec::new(),
            state: CompanionState::Skipped {
                reason: "no matching files".to_string(),
            },
            telemetry: SchedulerTelemetry::default(),
        };
    }
    let Some(linter) = resolve_ts_linter(root) else {
        return CompanionBatchOutcome {
            tool_name: "oxlint/biome".to_string(),
            findings: Vec::new(),
            state: CompanionState::Skipped {
                reason: "not installed".to_string(),
            },
            telemetry: SchedulerTelemetry::default(),
        };
    };
    let tool_name = match &linter {
        TsLinter::Oxlint(_) => "oxlint".to_string(),
        TsLinter::Biome(_) => "biome".to_string(),
    };
    let (findings, telemetry) = scheduler.run_batched_file_step(
        "companion_ts_lint",
        &existing,
        TS_LINT_MIN_BATCH,
        |batch| run_ts_linter_batch(root, &linter, batch),
    );
    CompanionBatchOutcome {
        tool_name,
        findings,
        state: CompanionState::Ran,
        telemetry,
    }
}

fn run_ts_linter_batch(root: &Path, linter: &TsLinter, batch: &[String]) -> Vec<Finding> {
    if batch.is_empty() {
        return Vec::new();
    }
    match linter {
        TsLinter::Oxlint(bin) => {
            let mut args = vec!["--format", "json"];
            args.extend(batch.iter().map(String::as_str));
            let Some(stdout) = run_nonempty_stdout(bin, &args, root, TS_LINT_TIMEOUT_MS) else {
                return Vec::new();
            };
            parse_oxlint_json(root, &stdout)
        }
        TsLinter::Biome(bin) => {
            let mut args = vec!["check", "--reporter=json"];
            args.extend(batch.iter().map(String::as_str));
            let Ok(out) = run_command_bounded(bin, &args, root, TS_LINT_TIMEOUT_MS) else {
                return Vec::new();
            };
            if out.timed_out || out.stdout.trim().is_empty() {
                return Vec::new();
            }
            parse_biome_json(root, &out.stdout)
        }
    }
}

#[must_use]
pub(crate) fn collect_zizmor_findings(root: &Path, gha_files: &[String]) -> CompanionBatchOutcome {
    let workflows: Vec<String> = gha_files
        .iter()
        .filter(|rel| is_gha_workflow_path(rel) && root.join(rel).is_file())
        .cloned()
        .collect();
    if workflows.is_empty() || !repo_has_gha_workflows(root) {
        return CompanionBatchOutcome {
            tool_name: "zizmor".to_string(),
            findings: Vec::new(),
            state: CompanionState::Skipped {
                reason: "no matching files".to_string(),
            },
            telemetry: SchedulerTelemetry::default(),
        };
    }
    if probe_tool("zizmor", "--version", root).is_none() {
        return CompanionBatchOutcome {
            tool_name: "zizmor".to_string(),
            findings: Vec::new(),
            state: CompanionState::Skipped {
                reason: "not installed".to_string(),
            },
            telemetry: SchedulerTelemetry::default(),
        };
    }
    let mut args = vec!["--offline", "--no-progress", "--format", "json"];
    args.extend(workflows.iter().map(String::as_str));
    let Some(stdout) = run_nonempty_stdout("zizmor", &args, root, TS_LINT_TIMEOUT_MS) else {
        return CompanionBatchOutcome {
            tool_name: "zizmor".to_string(),
            findings: Vec::new(),
            state: CompanionState::Ran,
            telemetry: SchedulerTelemetry::default(),
        };
    };
    CompanionBatchOutcome {
        tool_name: "zizmor".to_string(),
        findings: parse_zizmor_json(root, &stdout),
        state: CompanionState::Ran,
        telemetry: SchedulerTelemetry::default(),
    }
}

/// Parses `oxlint --format json` output into `OXLINT_*` findings.
#[must_use]
pub(crate) fn parse_oxlint_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let Some(diags) = val.get("diagnostics").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in diags {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let code = first_str(obj, &["code"]).unwrap_or("LINT");
        let rule_id = normalize_rule_id("OXLINT_", code);
        let raw_file = first_str(obj, &["filename", "file", "path"]).unwrap_or(".");
        let file = normalize_path(root, raw_file);
        let line = obj
            .get("labels")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|l| l.get("span"))
            .and_then(|s| s.get("line"))
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(1)
            .max(1);
        let severity = parse_severity(first_str(obj, &["severity"]).unwrap_or("warning"));
        let what = first_str(obj, &["message"])
            .unwrap_or("oxlint reported a TypeScript/JavaScript lint issue.");
        let why = companion_why(obj).unwrap_or_else(|| {
            "Flagged by oxlint static TypeScript/JavaScript analysis.".to_string()
        });
        let fix = companion_fix(obj)
            .unwrap_or_else(|| "Fix the oxlint diagnostic in the flagged source file.".to_string());
        out.push(Finding {
            rule_id,
            lang: Lang::TypeScript,
            layer: Layer::StaticD0,
            severity,
            file,
            line,
            what: what.to_string(),
            why,
            fix,
            snippet: code.to_string(),
        });
    }
    out
}

/// Parses `biome check --reporter=json` output into `BIOME_*` findings.
#[must_use]
pub(crate) fn parse_biome_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let Some(diags) = val.get("diagnostics").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in diags {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let category = first_str(obj, &["category", "code"]).unwrap_or("CHECK");
        let rule_id = normalize_rule_id("BIOME_", category);
        let loc = obj.get("location").and_then(Value::as_object);
        let raw_file = loc
            .and_then(|l| {
                l.get("path")
                    .and_then(Value::as_str)
                    .or_else(|| {
                        l.get("path")
                            .and_then(Value::as_object)
                            .and_then(|p| first_str(p, &["file", "path"]))
                    })
                    .or_else(|| first_str(l, &["file"]))
            })
            .unwrap_or(".");
        let file = normalize_path(root, raw_file);
        let line = loc
            .and_then(|l| {
                l.get("start")
                    .and_then(Value::as_object)
                    .and_then(|s| s.get("line"))
                    .or_else(|| l.get("line"))
                    .and_then(Value::as_u64)
            })
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(1)
            .max(1);
        let severity = parse_severity(first_str(obj, &["severity"]).unwrap_or("warning"));
        let what = first_str(obj, &["description", "message"])
            .unwrap_or("biome reported a TypeScript/JavaScript lint or format diagnostic.");
        let why = companion_why(obj).unwrap_or_else(|| {
            "Flagged by biome static TypeScript/JavaScript analysis.".to_string()
        });
        let fix = companion_fix(obj).unwrap_or_else(|| {
            "Fix the biome diagnostic or run `biome check --write`.".to_string()
        });
        out.push(Finding {
            rule_id,
            lang: Lang::TypeScript,
            layer: Layer::StaticD0,
            severity,
            file,
            line,
            what: what.to_string(),
            why,
            fix,
            snippet: category.to_string(),
        });
    }
    out
}

/// Parses `zizmor --offline --no-progress --format json` output into `ZIZMOR_*` findings.
#[must_use]
pub(crate) fn parse_zizmor_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let Some(items) = val.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        if obj.get("ignored").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let ident = first_str(obj, &["ident", "rule_id", "rule"]).unwrap_or("SECURITY");
        let rule_id = normalize_rule_id("ZIZMOR_", ident);
        let sev_raw = obj
            .get("determinations")
            .and_then(Value::as_object)
            .and_then(|d| first_str(d, &["severity"]))
            .unwrap_or("medium");
        let severity = parse_severity(sev_raw);
        let (file, line, annotation) = extract_zizmor_location(root, obj);
        let desc = first_str(obj, &["desc", "description", "message"])
            .unwrap_or("GitHub Actions workflow security finding");
        let what = match annotation {
            Some(note) if !note.is_empty() => format!("{desc} ({note})"),
            _ => desc.to_string(),
        };
        let why = companion_why(obj).unwrap_or_else(|| {
            "Flagged by zizmor static GitHub Actions workflow security audit.".to_string()
        });
        let fix = extract_zizmor_fix(obj);
        out.push(Finding {
            rule_id,
            lang: Lang::Agnostic,
            layer: Layer::StaticD0,
            severity,
            file,
            line,
            what,
            why,
            fix,
            snippet: ident.to_string(),
        });
    }
    out
}

fn extract_zizmor_location(
    root: &Path,
    obj: &serde_json::Map<String, Value>,
) -> (String, usize, Option<String>) {
    let Some(locs) = obj.get("locations").and_then(Value::as_array) else {
        return (".github/workflows".to_string(), 1, None);
    };
    let chosen = locs
        .iter()
        .find(|loc| {
            loc.get("symbolic")
                .and_then(|s| s.get("kind"))
                .and_then(Value::as_str)
                == Some("Primary")
        })
        .or_else(|| locs.first());
    let Some(loc) = chosen.and_then(Value::as_object) else {
        return (".github/workflows".to_string(), 1, None);
    };
    let raw_path = loc
        .get("symbolic")
        .and_then(|s| s.get("key"))
        .and_then(|k| k.get("Local"))
        .and_then(|l| l.get("verbatim_path"))
        .and_then(Value::as_str)
        .unwrap_or(".github/workflows");
    let annotation = loc
        .get("symbolic")
        .and_then(|s| s.get("annotation"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let line = loc
        .get("concrete")
        .and_then(|c| c.get("location"))
        .and_then(|l| l.get("start_point"))
        .and_then(|p| p.get("row"))
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(1)
        .max(1);
    (normalize_path(root, raw_path), line, annotation)
}

fn extract_zizmor_fix(obj: &serde_json::Map<String, Value>) -> String {
    let fix_title = obj
        .get("fixes")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(Value::as_object)
        .and_then(|f| first_str(f, &["title", "description"]));
    let url = first_str(obj, &["url", "docs_url"]);
    match (fix_title, url) {
        (Some(title), Some(u)) => format!("{title} (see {u})"),
        (Some(title), None) => title.to_string(),
        (None, Some(u)) => format!("Remediate the workflow issue (see {u})."),
        (None, None) => "Remediate the zizmor workflow security diagnostic.".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use unsloppy_schema::types::Severity;

    use super::*;

    #[test]
    fn parses_oxlint_biome_and_zizmor_json() {
        let ox = r#"{"diagnostics":[{"message":"Unused variable x","code":"eslint(no-unused-vars)","severity":"warning","help":"Remove x","filename":"src/app.ts","labels":[{"span":{"line":3,"column":7}}]}]}"#;
        let ox_out = parse_oxlint_json(Path::new("/repo"), ox);
        assert_eq!(ox_out.len(), 1);
        assert_eq!(ox_out[0].rule_id, "OXLINT_ESLINT_NO_UNUSED_VARS");
        assert_eq!(ox_out[0].file, "src/app.ts");
        assert_eq!(ox_out[0].line, 3);

        let bio = r#"banner
        {"diagnostics":[{"severity":"error","description":"Unexpected any","category":"lint/suspicious/noExplicitAny","location":{"path":"src/index.ts","start":{"line":9,"column":14}}}]}"#;
        let bio_out = parse_biome_json(Path::new("/repo"), bio);
        assert_eq!(bio_out.len(), 1);
        assert_eq!(bio_out[0].rule_id, "BIOME_LINT_SUSPICIOUS_NOEXPLICITANY");
        assert_eq!(bio_out[0].severity, Severity::Error);
        assert_eq!(bio_out[0].line, 9);

        let ziz = r#"[{"ident":"artipacked","desc":"credential persistence","url":"https://docs.zizmor.sh/audits/#artipacked","determinations":{"severity":"Medium"},"ignored":false,"locations":[{"symbolic":{"kind":"Primary","key":{"Local":{"verbatim_path":".github/workflows/ci.yml"}},"annotation":"missing persist-credentials: false"},"concrete":{"location":{"start_point":{"row":42}}}}],"fixes":[{"title":"set persist-credentials: false"}]},{"ident":"ignored-one","desc":"skip me","determinations":{"severity":"High"},"ignored":true,"locations":[]}]"#;
        let ziz_out = parse_zizmor_json(Path::new("/repo"), ziz);
        assert_eq!(ziz_out.len(), 1);
        assert_eq!(ziz_out[0].rule_id, "ZIZMOR_ARTIPACKED");
        assert_eq!(ziz_out[0].file, ".github/workflows/ci.yml");
        assert_eq!(ziz_out[0].line, 42);
        assert!(ziz_out[0].fix.contains("persist-credentials: false"));
    }
}
