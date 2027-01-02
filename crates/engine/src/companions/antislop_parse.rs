//! Markdown and JSON/SARIF audit report parsers for `anti-slop` (`ANTISLOP_*`).

use std::path::Path;

use serde_json::{Map, Value};
use unsloppy_schema::types::{Finding, Layer, Severity};

use super::util::{
    companion_fix, companion_why, extract_file_path, extract_items_array, extract_sarif_results,
    first_str, first_usize, infer_lang_from_path, join_notes, nested_usize, normalize_path,
    normalize_rule_id, parse_json_value, parse_severity,
};

const GENERIC_WHY: &str = "Flagged by anti-slop audit rules for generic AI UI, copy, accessibility, or code-comment patterns.";
const GENERIC_FIX: &str =
    "Resolve the cited anti-slop rule and re-run the anti-slop Delivery Gate.";

/// Parses an `anti-slop` Mode 2 audit Markdown report (`anti-slop/audit-NNN-YYYY-MM-DD.md`)
/// into `unsloppy` `Finding` entries, skipping resolved/checked-off/passing items.
#[must_use]
pub(crate) fn parse_antislop_audit_md(root: &Path, rel_report: &str, raw: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("<!--")
            || is_resolved_line(trimmed)
        {
            continue;
        }

        let Some(rule_token) = extract_rule_token(trimmed) else {
            continue;
        };
        let rule_id = normalize_rule_id("ANTISLOP_", rule_token);
        let severity = classify_antislop_severity(trimmed);
        let (file, line_no) = extract_file_and_line(root, trimmed)
            .unwrap_or_else(|| (rel_report.to_string(), idx + 1));

        let why = extract_inline_clause(trimmed, "why:")
            .or_else(|| known_antislop_why(rule_token).map(ToString::to_string))
            .unwrap_or_else(|| GENERIC_WHY.to_string());
        let fix = extract_inline_clause(trimmed, "fix:")
            .or_else(|| extract_inline_clause(trimmed, "help:"))
            .or_else(|| known_antislop_fix(rule_token).map(ToString::to_string))
            .unwrap_or_else(|| GENERIC_FIX.to_string());

        findings.push(Finding {
            rule_id,
            lang: infer_lang_from_path(&file),
            layer: Layer::AiAuditA1,
            severity,
            file,
            line: line_no,
            what: trimmed.to_string(),
            why,
            fix,
            snippet: rule_token.to_string(),
        });
    }
    findings
}

/// Parses a structured JSON or SARIF 2.1.0 `anti-slop` audit report (`anti-slop/audit-*.json`),
/// preserving companion-supplied guidance, severity, and notes on unknown/future rule IDs.
#[must_use]
pub(crate) fn parse_antislop_json(root: &Path, rel_report: &str, raw: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(raw) else {
        return Vec::new();
    };
    if let Some(items) = extract_items_array(
        &val,
        &["findings", "diagnostics", "issues", "items", "violations"],
    ) {
        return items
            .iter()
            .filter_map(|item| parse_antislop_json_item(root, rel_report, item))
            .collect();
    }
    extract_sarif_results(root, &val)
        .into_iter()
        .map(|res| {
            let file = if res.file == "." {
                rel_report.to_string()
            } else {
                res.file
            };
            let rule_id = normalize_rule_id("ANTISLOP_", &res.rule_id);
            let why = res
                .why
                .or_else(|| known_antislop_why(&res.rule_id).map(ToString::to_string))
                .unwrap_or_else(|| GENERIC_WHY.to_string());
            let fix = res
                .fix
                .or_else(|| known_antislop_fix(&res.rule_id).map(ToString::to_string))
                .unwrap_or_else(|| GENERIC_FIX.to_string());
            Finding {
                rule_id,
                lang: infer_lang_from_path(&file),
                layer: Layer::AiAuditA1,
                severity: res.severity,
                file,
                line: res.line,
                what: res.message,
                why,
                fix,
                snippet: res.rule_id,
            }
        })
        .collect()
}

fn parse_antislop_json_item(root: &Path, rel_report: &str, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    if is_resolved_json_item(obj) {
        return None;
    }
    let raw_rule = first_str(obj, &["rule_id", "rule", "code", "id"]).unwrap_or("AUDIT");
    let rule_id = normalize_rule_id("ANTISLOP_", raw_rule);
    let raw_file = extract_file_path(obj).unwrap_or(rel_report);
    let file = normalize_path(root, raw_file);
    let line = first_usize(obj, &["line", "line_number", "start_line"])
        .or_else(|| nested_usize(obj, "location", &["line", "start_line"]))
        .unwrap_or(1)
        .max(1);
    let severity =
        parse_severity(first_str(obj, &["severity", "level", "priority"]).unwrap_or("warning"));
    let what = first_str(obj, &["message", "what", "description", "title"])
        .unwrap_or("Flagged by anti-slop audit.")
        .to_string();
    let why = companion_why(obj)
        .or_else(|| known_antislop_why(raw_rule).map(ToString::to_string))
        .unwrap_or_else(|| GENERIC_WHY.to_string());
    let fix = companion_fix(obj)
        .or_else(|| known_antislop_fix(raw_rule).map(ToString::to_string))
        .unwrap_or_else(|| GENERIC_FIX.to_string());
    let notes = join_notes(obj, 3);
    let snippet = first_str(obj, &["snippet", "selector"]).map_or_else(
        || {
            if notes.is_empty() {
                raw_rule.to_string()
            } else {
                notes
            }
        },
        ToString::to_string,
    );
    Some(Finding {
        rule_id,
        lang: infer_lang_from_path(&file),
        layer: Layer::AiAuditA1,
        severity,
        file,
        line,
        what,
        why,
        fix,
        snippet,
    })
}

fn is_resolved_json_item(obj: &Map<String, Value>) -> bool {
    if obj.get("resolved").and_then(Value::as_bool) == Some(true)
        || obj.get("fixed").and_then(Value::as_bool) == Some(true)
    {
        return true;
    }
    first_str(obj, &["status", "state"]).is_some_and(|s| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "fixed" | "resolved" | "pass" | "passed" | "ok" | "skipped" | "waived"
        )
    })
}

fn known_antislop_why(token: &str) -> Option<&'static str> {
    match token.trim().to_ascii_uppercase().as_str() {
        "R-25" | "R_25" | "ANTISLOP_R_25" => Some(
            "Low contrast text or non-text controls fail WCAG AA (4.5:1 normal, 3:1 large/UI) and exclude low-vision users.",
        ),
        "R-32" | "R_32" | "ANTISLOP_R_32" | "R-34" | "R_34" | "ANTISLOP_R_34" => Some(
            "Removing focus outlines or mouse-only interactions makes interfaces unusable for keyboard and assistive-tech users.",
        ),
        "R-37" | "R_37" | "ANTISLOP_R_37" => Some(
            "Without an explicit DESIGN.md direction, UI output regresses to generic AI templates.",
        ),
        "DELIVERY_GATE" | "ANTISLOP_DELIVERY_GATE" => Some(
            "The anti-slop Delivery Gate failed: unresolved Hard Gate or accessibility defects remain.",
        ),
        _ => None,
    }
}

fn known_antislop_fix(token: &str) -> Option<&'static str> {
    match token.trim().to_ascii_uppercase().as_str() {
        "R-25" | "R_25" | "ANTISLOP_R_25" => Some(
            "Verify color pairs with `contrast-check.py` (4.5:1 normal, 3:1 large/UI) and adjust foreground/background colors.",
        ),
        "R-32" | "R_32" | "ANTISLOP_R_32" | "R-34" | "R_34" | "ANTISLOP_R_34" => Some(
            "Provide visible `:focus-visible` outlines (>= 3:1 contrast) and full Tab/Enter/Escape keyboard operation.",
        ),
        "R-37" | "R_37" | "ANTISLOP_R_37" => Some(
            "Define palette, typography, and layout dials in DESIGN.md before shipping UI edits.",
        ),
        _ => None,
    }
}

fn extract_inline_clause(line: &str, label: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let idx = lower.find(label)?;
    if idx > 0 && lower.as_bytes()[idx - 1].is_ascii_alphanumeric() {
        return None;
    }
    let after = line.get(idx + label.len()..)?.trim();
    let cut = after
        .find(" | ")
        .or_else(|| after.find(" ; "))
        .unwrap_or(after.len());
    let clause = after.get(..cut)?.trim().trim_end_matches('|').trim();
    (!clause.is_empty()).then(|| clause.to_string())
}

fn is_resolved_line(trimmed: &str) -> bool {
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("- [x]")
        || lower.starts_with("* [x]")
        || lower.contains("[fixed]")
        || lower.contains("[resolved]")
        || lower.contains("(fixed)")
        || lower.contains("(resolved)")
        || lower.contains("| pass |")
        || lower.contains(": pass")
        || trimmed.contains("~~")
}

fn extract_rule_token(line: &str) -> Option<&str> {
    if let Some(tok) = scan_prefixed_token(line, "ANTISLOP_") {
        return Some(tok);
    }
    let bytes = line.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if !prev_ok {
            continue;
        }
        let head = bytes[i].to_ascii_uppercase();
        if (head == b'R' || head == b'C') && bytes[i + 1] == b'-' && bytes[i + 2].is_ascii_digit() {
            let end = advance_rule_suffix(bytes, i + 2);
            return line.get(i..end);
        }
        if head == b'R' && bytes[i + 1].is_ascii_digit() {
            let mut digits_end = i + 1;
            while digits_end < bytes.len() && bytes[digits_end].is_ascii_digit() {
                digits_end += 1;
            }
            if digits_end + 1 < bytes.len()
                && (bytes[digits_end] == b'_' || bytes[digits_end] == b'-')
                && bytes[digits_end + 1].is_ascii_alphanumeric()
            {
                let end = advance_rule_suffix(bytes, digits_end);
                return line.get(i..end);
            }
        }
    }
    let upper = line.to_ascii_uppercase();
    if upper.contains("DELIVERY GATE") && upper.contains("FAIL") {
        return Some("DELIVERY_GATE");
    }
    None
}

fn scan_prefixed_token<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let upper = line.to_ascii_uppercase();
    let bytes = line.as_bytes();
    let mut offset = 0usize;
    while let Some(rel) = upper.get(offset..).and_then(|s| s.find(prefix)) {
        let start = offset + rel;
        let prev_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let after_prefix = start + prefix.len();
        if prev_ok && after_prefix < bytes.len() && bytes[after_prefix].is_ascii_alphanumeric() {
            let mut end = after_prefix;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_' || bytes[end] == b'-')
            {
                end += 1;
            }
            while end > after_prefix && matches!(bytes[end - 1], b'_' | b'-') {
                end -= 1;
            }
            if end > after_prefix {
                return line.get(start..end);
            }
        }
        offset = start + 1;
    }
    None
}

fn advance_rule_suffix(bytes: &[u8], start_digits: usize) -> usize {
    let mut end = start_digits;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    while end + 1 < bytes.len()
        && (bytes[end] == b'_' || bytes[end] == b'-')
        && bytes[end + 1].is_ascii_alphanumeric()
    {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_alphanumeric() {
            end += 1;
        }
    }
    end
}

fn classify_antislop_severity(line: &str) -> Severity {
    let upper = line.to_ascii_uppercase();
    if upper.contains("[HIGH]")
        || upper.contains("HIGH:")
        || upper.contains("HARD GATE")
        || upper.contains("[FAIL]")
        || upper.contains("| FAIL")
        || upper.contains("FAIL |")
    {
        Severity::Error
    } else {
        Severity::Warning
    }
}

fn extract_file_and_line(root: &Path, line: &str) -> Option<(String, usize)> {
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        let after = rest.get(start + 1..)?;
        let end = after.find('`')?;
        let token = after.get(..end)?.trim();
        rest = after.get(end + 1..)?;

        if !token.contains('/') || token.contains(' ') {
            continue;
        }
        let (path_part, line_no) = match token.rsplit_once(':') {
            Some((p, l)) => match l.parse::<usize>() {
                Ok(n) if n > 0 => (p, n),
                _ => (token, 1),
            },
            None => (token, 1),
        };
        return Some((normalize_path(root, path_part), line_no));
    }
    None
}
