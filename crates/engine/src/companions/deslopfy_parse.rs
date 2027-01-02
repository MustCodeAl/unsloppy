//! Lenient JSON and SARIF 2.1.0 diagnostic parsers for `cargo-deslopfy` (`DESLOPFY_*`).

use std::path::Path;

use serde_json::Value;
use unsloppy_schema::types::{Finding, Lang, Layer, Severity};

use super::util::{
    companion_fix, companion_why, extract_file_path, extract_items_array, extract_sarif_results,
    first_str, first_usize, join_notes, nested_usize, normalize_path, normalize_rule_id,
    parse_json_value, parse_severity,
};

/// Parses `cargo deslopfy --format json` (or SARIF 2.1.0) stdout into `Finding` entries,
/// covering `findings`, `stale_baseline`, `disabled_core`, and file-level analysis errors.
#[must_use]
pub(crate) fn parse_deslopfy_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    if let Some(items) = extract_items_array(
        &val,
        &["findings", "diagnostics", "issues", "warnings", "results"],
    ) {
        out.extend(items.iter().filter_map(|i| parse_deslopfy_item(root, i)));
    } else {
        out.extend(extract_sarif_results(root, &val).into_iter().map(|res| {
            Finding {
                rule_id: normalize_rule_id("DESLOPFY_", &res.rule_id),
                lang: Lang::Rust,
                layer: Layer::BuildD1,
                severity: res.severity,
                file: res.file,
                line: res.line,
                what: res.message,
                why: res.why.unwrap_or_else(|| {
                    "Detected by cargo-deslopfy deterministic Rust AI-slop and bug-pattern analysis."
                        .to_string()
                }),
                fix: res.fix.unwrap_or_else(|| {
                    "Address the cargo-deslopfy finding or configure deslopfy.toml.".to_string()
                }),
                snippet: res.rule_id,
            }
        }));
    }
    if let Some(obj) = val.as_object() {
        if let Some(stale) = obj.get("stale_baseline").and_then(Value::as_array) {
            out.extend(stale.iter().map(|i| parse_stale_baseline_item(root, i)));
        }
        if let Some(disabled) = obj.get("disabled_core").and_then(Value::as_array) {
            out.extend(disabled.iter().filter_map(parse_disabled_core_item));
        }
        if let Some(files) = obj.get("files").and_then(Value::as_array) {
            out.extend(files.iter().filter_map(|f| parse_file_error_item(root, f)));
        }
    }
    out
}

fn parse_deslopfy_item(root: &Path, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    let raw_rule = first_str(obj, &["rule_id", "rule", "code", "lint", "id"]).unwrap_or("FINDING");
    let rule_id = normalize_rule_id("DESLOPFY_", raw_rule);
    let raw_file = extract_file_path(obj).unwrap_or(".");
    let file = normalize_path(root, raw_file);
    let line = first_usize(obj, &["line", "line_number", "start_line"])
        .or_else(|| nested_usize(obj, "location", &["line", "start_line"]))
        .or_else(|| nested_usize(obj, "span", &["line", "start_line"]))
        .unwrap_or(1)
        .max(1);
    let severity = parse_severity(first_str(obj, &["severity", "level"]).unwrap_or("warning"));
    let what = first_str(obj, &["message", "what", "description", "title"])
        .unwrap_or("Reported by cargo deslopfy.")
        .to_string();
    let why = companion_why(obj).unwrap_or_else(|| {
        "Detected by cargo-deslopfy deterministic Rust AI-slop and bug-pattern analysis."
            .to_string()
    });
    let fix = companion_fix(obj).unwrap_or_else(|| {
        "Address the cargo-deslopfy finding or configure deslopfy.toml.".to_string()
    });
    let snippet = first_str(obj, &["snippet", "code_snippet", "source"])
        .and_then(|s| s.lines().next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| join_notes(obj, 3), ToString::to_string);

    Some(Finding {
        rule_id,
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity,
        file,
        line,
        what,
        why,
        fix,
        snippet,
    })
}

fn parse_stale_baseline_item(root: &Path, item: &Value) -> Finding {
    if let Some(obj) = item.as_object() {
        let raw_file = first_str(obj, &["file", "path", "file_path"]).unwrap_or(".");
        let rule = first_str(obj, &["rule", "rule_id", "code"]).unwrap_or("unknown");
        let line = first_usize(obj, &["line", "line_number"])
            .unwrap_or(1)
            .max(1);
        let delta = match (first_usize(obj, &["baseline"]), first_usize(obj, &["now"])) {
            (Some(base), Some(now)) => format!(" (baseline {base} -> now {now})"),
            _ => String::new(),
        };
        return Finding {
            rule_id: "DESLOPFY_STALE_BASELINE".to_string(),
            lang: Lang::Rust,
            layer: Layer::BuildD1,
            severity: Severity::Warning,
            file: normalize_path(root, raw_file),
            line,
            what: format!("Stale cargo-deslopfy baseline entry for rule '{rule}'{delta}."),
            why: "Stale baseline entries mask future regressions if matching code reappears."
                .to_string(),
            fix: "Run `cargo deslopfy baseline` to regenerate deslopfy-baseline.toml and lock in the improvement."
                .to_string(),
            snippet: rule.to_string(),
        };
    }
    let label = item.as_str().unwrap_or("entry");
    Finding {
        rule_id: "DESLOPFY_STALE_BASELINE".to_string(),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file: ".".to_string(),
        line: 1,
        what: format!("Stale cargo-deslopfy baseline entry: '{label}'."),
        why: "Stale baseline entries mask future regressions if matching code reappears."
            .to_string(),
        fix: "Run `cargo deslopfy baseline` to regenerate deslopfy-baseline.toml and lock in the improvement."
            .to_string(),
        snippet: label.to_string(),
    }
}

fn parse_disabled_core_item(item: &Value) -> Option<Finding> {
    let reason = item
        .as_object()
        .and_then(|o| first_str(o, &["reason"]))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let rule = item
        .as_str()
        .or_else(|| {
            item.as_object()
                .and_then(|o| first_str(o, &["rule", "rule_id", "id", "name"]))
        })?
        .trim();
    if rule.is_empty() {
        return None;
    }
    let what = match reason {
        Some(why_off) => {
            format!(
                "Core cargo-deslopfy rule '{rule}' is disabled in deslopfy.toml (reason: {why_off})."
            )
        }
        None => format!("Core cargo-deslopfy rule '{rule}' is disabled in project configuration."),
    };
    Some(Finding {
        rule_id: "DESLOPFY_DISABLED_CORE".to_string(),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file: "deslopfy.toml".to_string(),
        line: 1,
        what,
        why: "Disabling core deslopfy rules weakens deterministic AI-slop and bug detection."
            .to_string(),
        fix: "Re-enable the core rule in deslopfy.toml or record a scoped waiver.".to_string(),
        snippet: rule.to_string(),
    })
}

fn parse_file_error_item(root: &Path, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    let err = first_str(obj, &["error", "parse_error", "failure"])?;
    let raw_file = first_str(obj, &["file", "path", "file_path"]).unwrap_or(".");
    Some(Finding {
        rule_id: "DESLOPFY_FILE_ERROR".to_string(),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file: normalize_path(root, raw_file),
        line: 1,
        what: format!("cargo-deslopfy could not analyze file: {err}"),
        why: "Unparsed files bypass cargo-deslopfy's static checks.".to_string(),
        fix: "Fix syntax or I/O issues so cargo-deslopfy can analyze this file.".to_string(),
        snippet: String::new(),
    })
}
