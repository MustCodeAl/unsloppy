//! Shared JSON extraction, path normalization, and rule-ID helpers for companion-tool ingesters.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{Map, Value};
use unsloppy_schema::types::Severity;
use unsloppy_sys::{CommandOutput, run_command_bounded};

pub(crate) use super::capabilities::{CliCapabilities, probe_cli_capabilities};
pub(crate) use crate::scheduler::infer_lang_from_path;

/// Whether the workspace contains discovered source files (prevents empty-index false positives).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WorkspaceFiles {
    HasSources,
    Empty,
}

pub(crate) fn parse_json_value(stdout: &str) -> Option<Value> {
    if let Ok(val) = serde_json::from_str::<Value>(stdout) {
        return Some(val);
    }
    let start = stdout.find(['{', '['])?;
    let end = stdout.rfind(['}', ']'])?;
    if end < start {
        return None;
    }
    serde_json::from_str::<Value>(&stdout[start..=end]).ok()
}

pub(crate) fn extract_items_array<'a>(val: &'a Value, keys: &[&str]) -> Option<&'a Vec<Value>> {
    if let Some(arr) = val.as_array() {
        return Some(arr);
    }
    let obj = val.as_object()?;
    for key in keys {
        if let Some(arr) = obj.get(*key).and_then(Value::as_array) {
            return Some(arr);
        }
    }
    None
}

pub(crate) fn first_str<'a>(
    obj: &'a serde_json::Map<String, Value>,
    keys: &[&str],
) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
}

pub(crate) fn nested_str<'a>(
    obj: &'a serde_json::Map<String, Value>,
    parent: &str,
    keys: &[&str],
) -> Option<&'a str> {
    let sub = obj.get(parent)?.as_object()?;
    first_str(sub, keys)
}

pub(crate) fn first_usize(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<usize> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_u64))
        .and_then(|n| usize::try_from(n).ok())
}

pub(crate) fn nested_usize(
    obj: &serde_json::Map<String, Value>,
    parent: &str,
    keys: &[&str],
) -> Option<usize> {
    let sub = obj.get(parent)?.as_object()?;
    first_usize(sub, keys)
}

pub(crate) struct JsonCompanionSpec<'a> {
    pub(crate) probe_program: &'a str,
    pub(crate) help_args: &'a [&'a str],
    pub(crate) json_flag: &'a str,
    pub(crate) run_program: &'a str,
    pub(crate) run_args: &'a [&'a str],
    pub(crate) timeout_ms: u64,
}

pub(crate) fn extract_file_path(obj: &Map<String, Value>) -> Option<&str> {
    first_str(obj, &["file", "path", "file_path"])
        .or_else(|| nested_str(obj, "location", &["file", "path"]))
        .or_else(|| nested_str(obj, "span", &["file", "path"]))
        .or_else(|| nested_str(obj, "target_location", &["file", "path"]))
}

pub(crate) fn extract_line_number(obj: &Map<String, Value>) -> usize {
    first_usize(obj, &["line", "start_line"])
        .unwrap_or(1)
        .max(1)
}

pub(crate) fn run_nonempty_stdout(
    program: &str,
    args: &[&str],
    root: &Path,
    timeout_ms: u64,
) -> Option<String> {
    let out = run_command_bounded(program, args, root, timeout_ms).ok()?;
    if out.timed_out || out.stdout.trim().is_empty() {
        return None;
    }
    Some(out.stdout)
}

pub(crate) fn run_json_companion(root: &Path, spec: &JsonCompanionSpec<'_>) -> Option<String> {
    let caps = probe_cli_capabilities(spec.probe_program, spec.help_args, None, root);
    if caps.advertised_flag(spec.json_flag) == Some(false) {
        return None;
    }
    run_nonempty_stdout(spec.run_program, spec.run_args, root, spec.timeout_ms)
}

pub(crate) fn run_nonzero_command(
    program: &str,
    args: &[&str],
    root: &Path,
    timeout_ms: u64,
) -> Option<CommandOutput> {
    let out = run_command_bounded(program, args, root, timeout_ms).ok()?;
    if out.timed_out || out.exit_code == Some(0) {
        return None;
    }
    Some(out)
}

pub(crate) fn normalize_rule_id(prefix: &str, raw: &str) -> String {
    let upper: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = upper.trim_matches('_');
    if trimmed.starts_with(prefix) {
        trimmed.to_string()
    } else {
        format!("{prefix}{trimmed}")
    }
}

pub(crate) fn normalize_path(root: &Path, raw: &str) -> String {
    let p = Path::new(raw);
    let rel = p.strip_prefix(root).unwrap_or(p);
    let text = rel.to_string_lossy().replace('\\', "/");
    let clean = text.trim_start_matches("./");
    if clean.is_empty() {
        ".".to_string()
    } else {
        clean.to_string()
    }
}

pub(crate) fn parse_severity(raw: &str) -> Severity {
    match raw.trim().to_ascii_lowercase().as_str() {
        "error" | "err" | "high" | "critical" | "fatal" | "blocker" => Severity::Error,
        _ => Severity::Warning,
    }
}

/// Extracts companion-supplied rationale (`why`, `rationale`, `explanation`, `category`) when present.
#[must_use]
pub(crate) fn companion_why(obj: &Map<String, Value>) -> Option<String> {
    first_str(obj, &["why", "rationale", "explanation", "category"]).map(|s| s.trim().to_string())
}

/// Extracts companion-supplied remediation (`fix`, `help`, `suggestion`, `remediation`, `recommendation`),
/// appending any documentation URL (`url`, `docs_url`, `help_uri`, `helpUri`) when provided.
pub(crate) fn format_text_with_link(text: Option<&str>, link: Option<&str>) -> Option<String> {
    match (text, link) {
        (Some(t), Some(u)) if !t.contains(u) => Some(format!("{t} (see {u})")),
        (Some(t), _) => Some(t.to_string()),
        (None, Some(u)) => Some(format!("See {u}")),
        (None, None) => None,
    }
}

#[must_use]
pub(crate) fn companion_fix(obj: &Map<String, Value>) -> Option<String> {
    let base = first_str(
        obj,
        &["fix", "help", "suggestion", "remediation", "recommendation"],
    )
    .map(str::trim);
    let url = first_str(obj, &["url", "docs_url", "help_uri", "helpUri"]).map(str::trim);
    format_text_with_link(base, url)
}

/// Joins up to `limit` non-empty note entries from a companion diagnostic's `notes` array.
#[must_use]
pub(crate) fn join_notes(obj: &Map<String, Value>, limit: usize) -> String {
    obj.get("notes")
        .and_then(Value::as_array)
        .map_or_default(|notes| {
            notes
                .iter()
                .filter_map(|entry| {
                    entry.as_str().or_else(|| {
                        entry
                            .as_object()
                            .and_then(|o| first_str(o, &["message", "text", "note"]))
                    })
                })
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(limit)
                .collect::<Vec<_>>()
                .join("; ")
        })
}

/// Normalized entry extracted from a SARIF 2.1.0 `runs[*].results[*]` payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SarifResult {
    pub(crate) rule_id: String,
    pub(crate) severity: Severity,
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) message: String,
    pub(crate) why: Option<String>,
    pub(crate) fix: Option<String>,
}

/// Leniently extracts results and rule metadata from a SARIF 2.1.0 JSON payload, tolerating extra fields.
#[must_use]
pub(crate) fn extract_sarif_results(root: &Path, val: &Value) -> Vec<SarifResult> {
    let Some(runs) = val.get("runs").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for run in runs {
        let rules = index_sarif_rules(run);
        let Some(results) = run.get("results").and_then(Value::as_array) else {
            continue;
        };
        for item in results {
            if let Some(parsed) = parse_sarif_result(root, item, &rules) {
                out.push(parsed);
            }
        }
    }
    out
}

fn index_sarif_rules(run: &Value) -> HashMap<&str, &Map<String, Value>> {
    let mut map = HashMap::new();
    let Some(rules) = run
        .get("tool")
        .and_then(|t| t.get("driver"))
        .and_then(|d| d.get("rules"))
        .and_then(Value::as_array)
    else {
        return map;
    };
    for rule in rules {
        if let Some(obj) = rule.as_object()
            && let Some(id) = first_str(obj, &["id"])
        {
            map.insert(id, obj);
        }
    }
    map
}

fn parse_sarif_result(
    root: &Path,
    item: &Value,
    rules: &HashMap<&str, &Map<String, Value>>,
) -> Option<SarifResult> {
    let obj = item.as_object()?;
    let rule_id = first_str(obj, &["ruleId"]).unwrap_or("FINDING").to_string();
    let severity = first_str(obj, &["level"]).map_or(Severity::Warning, parse_severity);
    let message = nested_str(obj, "message", &["text", "markdown"])
        .unwrap_or("Reported by companion SARIF output.")
        .trim()
        .to_string();
    let (file, line) = extract_sarif_location(root, obj);
    let rule_meta = rules.get(rule_id.as_str()).copied();
    let props = obj.get("properties").and_then(Value::as_object);

    let why = props.and_then(companion_why).or_else(|| {
        rule_meta.and_then(|rm| {
            nested_str(rm, "fullDescription", &["text", "markdown"])
                .or_else(|| nested_str(rm, "shortDescription", &["text", "markdown"]))
                .map(|s| s.trim().to_string())
        })
    });
    let fix = props.and_then(companion_fix).or_else(|| {
        rule_meta.and_then(|rm| {
            let text = nested_str(rm, "help", &["text", "markdown"]).map(str::trim);
            let uri = first_str(rm, &["helpUri"]).map(str::trim);
            format_text_with_link(text, uri)
        })
    });

    Some(SarifResult {
        rule_id,
        severity,
        file,
        line,
        message,
        why,
        fix,
    })
}

fn extract_sarif_location(root: &Path, obj: &Map<String, Value>) -> (String, usize) {
    let phys = obj
        .get("locations")
        .and_then(Value::as_array)
        .and_then(|locs| locs.first())
        .and_then(|loc| loc.get("physicalLocation"));
    let raw_uri = phys
        .and_then(|p| p.get("artifactLocation"))
        .and_then(Value::as_object)
        .and_then(|al| first_str(al, &["uri"]))
        .unwrap_or(".");
    let clean_uri = raw_uri.strip_prefix("file://").unwrap_or(raw_uri);
    let file = normalize_path(root, clean_uri);
    let line = phys
        .and_then(|p| p.get("region"))
        .and_then(Value::as_object)
        .and_then(|reg| first_usize(reg, &["startLine"]))
        .unwrap_or(1)
        .max(1);
    (file, line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_companion_guidance_and_sarif_results_with_extra_fields() {
        let sarif = r#"{
            "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
            "version": "2.1.0",
            "future_top_level": {"extra": true},
            "runs": [
                {
                    "tool": {
                        "driver": {
                            "name": "future-tool",
                            "rules": [
                                {
                                    "id": "future-lint",
                                    "shortDescription": {"text": "Future structural invariant broken."},
                                    "help": {"text": "Split the shared boundary cleanly."},
                                    "helpUri": "https://example.invalid/rules/future-lint"
                                }
                            ]
                        }
                    },
                    "results": [
                        {
                            "ruleId": "future-lint",
                            "level": "error",
                            "message": {"text": "Cross-layer call detected"},
                            "futureField": 42,
                            "locations": [
                                {
                                    "physicalLocation": {
                                        "artifactLocation": {"uri": "crates/app/src/main.rs"},
                                        "region": {"startLine": 19}
                                    }
                                }
                            ]
                        }
                    ]
                }
            ]
        }"#;
        let val = parse_json_value(sarif).expect("parse valid sarif json");
        let results = extract_sarif_results(Path::new("/repo"), &val);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].rule_id, "future-lint");
        assert_eq!(results[0].severity, Severity::Error);
        assert_eq!(results[0].file, "crates/app/src/main.rs");
        assert_eq!(results[0].line, 19);
        assert_eq!(
            results[0].why.as_deref(),
            Some("Future structural invariant broken.")
        );
        assert!(
            results[0]
                .fix
                .as_deref()
                .is_some_and(|f| f.contains("Split the shared boundary")
                    && f.contains("https://example.invalid/rules/future-lint"))
        );
    }
}
