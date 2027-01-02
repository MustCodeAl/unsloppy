//! Structured finding collectors & parsers for coverage, mutation testing, UB checks,
//! and incremental porting/optimization companions:
//! `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`, `rust-anything`, and `fast-anything`.

use std::fs;
use std::path::Path;

use serde_json::Value;
use unsloppy_schema::config::{env_flag, resolve_state_file};
use unsloppy_schema::types::{Finding, Lang, Layer, Severity};
use unsloppy_sys::probe_tool;

use crate::companion_util::{
    JsonCompanionSpec, companion_fix, companion_why, extract_items_array, extract_line_number,
    first_str, infer_lang_from_path, normalize_path, normalize_rule_id, parse_json_value,
    parse_severity, run_json_companion, run_nonzero_command,
};

const TOOL_TIMEOUT_MS: u64 = 20_000;

/// Collects findings from `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`,
/// `rust-anything`, and `fast-anything` (from cached reports or fast live probes).
#[must_use]
pub(crate) fn collect_deep_companion_findings(
    root: &Path,
    min_cov_lines: Option<u8>,
) -> Vec<Finding> {
    let mut out = Vec::new();
    out.extend(collect_llvm_cov_findings(root, min_cov_lines));
    out.extend(collect_mutants_findings(root));
    out.extend(collect_careful_findings(root));
    out.extend(collect_rust_anything_findings(root));
    out.extend(collect_fast_anything_findings(root));
    out
}

fn collect_llvm_cov_findings(root: &Path, min_cov_lines: Option<u8>) -> Vec<Finding> {
    let threshold = f64::from(min_cov_lines.unwrap_or(80));
    if let Some((_, p)) = resolve_state_file(root, "llvm-cov.json")
        && let Ok(raw) = fs::read_to_string(p)
    {
        return parse_llvm_cov_json(root, &raw, threshold);
    }
    if !env_flag("DEEP_FINDINGS") || !root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    if probe_tool("cargo-llvm-cov", "--version", root).is_none() {
        return Vec::new();
    }
    let Some(stdout) = run_json_companion(
        root,
        &JsonCompanionSpec {
            probe_program: "cargo-llvm-cov",
            help_args: &["llvm-cov", "--help"],
            json_flag: "--json",
            run_program: "cargo",
            run_args: &["llvm-cov", "--workspace", "--json", "--summary-only"],
            timeout_ms: TOOL_TIMEOUT_MS,
        },
    ) else {
        return Vec::new();
    };
    parse_llvm_cov_json(root, &stdout, threshold)
}

/// Parses `cargo llvm-cov --json --summary-only` into `CARGO_LLVM_COV_LOW_COVERAGE` findings.
#[must_use]
pub(crate) fn parse_llvm_cov_json(root: &Path, stdout: &str, min_lines_pct: f64) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let Some(data) = val.get("data").and_then(Value::as_array) else {
        return out;
    };
    for entry in data {
        if let Some(files) = entry.get("files").and_then(Value::as_array) {
            for f in files {
                let Some(pct) = f
                    .get("summary")
                    .and_then(|s| s.get("lines"))
                    .and_then(|l| l.get("percent"))
                    .and_then(Value::as_f64)
                else {
                    continue;
                };
                if pct < min_lines_pct {
                    let filename = f
                        .get("filename")
                        .and_then(Value::as_str)
                        .map_or_else(|| ".".to_string(), |p| normalize_path(root, p));
                    out.push(Finding {
                        rule_id: "CARGO_LLVM_COV_LOW_COVERAGE".to_string(),
                        lang: Lang::Rust,
                        layer: Layer::RuntimeD2,
                        severity: Severity::Warning,
                        file: filename,
                        line: 1,
                        what: format!(
                            "Line coverage is {pct:.1}%, below the {min_lines_pct:.0}% threshold (cargo-llvm-cov)."
                        ),
                        why: "Uncovered branches hide regressions and untested error paths."
                            .to_string(),
                        fix: "Add unit or integration tests covering the uncovered branches and re-run `cargo llvm-cov`.".to_string(),
                        snippet: format!("lines={pct:.1}% < {min_lines_pct:.0}%"),
                    });
                }
            }
        }
    }
    out
}

fn collect_mutants_findings(root: &Path) -> Vec<Finding> {
    if let Ok(raw) = fs::read_to_string(root.join("mutants.out/missed.txt")) {
        return parse_mutants_missed_txt(root, &raw);
    }
    if let Some((_, path)) = resolve_state_file(root, "cargo-mutants-missed.txt")
        && let Ok(raw) = fs::read_to_string(path)
    {
        return parse_mutants_missed_txt(root, &raw);
    }
    Vec::new()
}

/// Parses `mutants.out/missed.txt` lines (`src/lib.rs:42:5: replace ... with ...`) into `CARGO_MUTANTS_MISSED_MUTANT` findings.
#[must_use]
pub(crate) fn parse_mutants_missed_txt(root: &Path, raw: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let parts: Vec<&str> = line.splitn(4, ':').collect();
        let (file, line_no, desc) = if parts.len() >= 4 {
            let f = normalize_path(root, parts[0].trim());
            let l = parse_line_num(parts[1]);
            (f, l, parts[3].trim())
        } else {
            (".".to_string(), 1, line)
        };
        out.push(Finding {
            rule_id: "CARGO_MUTANTS_MISSED_MUTANT".to_string(),
            lang: Lang::Rust,
            layer: Layer::RuntimeD2,
            severity: Severity::Warning,
            file,
            line: line_no,
            what: format!("Surviving mutant (missed by tests): {desc}"),
            why: "Tests still passed after mutating production logic, indicating a missing assertion or branch test.".to_string(),
            fix: "Add a focused test that fails when this mutation is applied, then re-run `cargo mutants`.".to_string(),
            snippet: line.to_string(),
        });
    }
    out
}

fn collect_careful_findings(root: &Path) -> Vec<Finding> {
    if let Some((_, path)) = resolve_state_file(root, "cargo-careful.log")
        && let Ok(raw) = fs::read_to_string(path)
    {
        return parse_careful_output(root, &raw);
    }
    Vec::new()
}

/// Parses `cargo careful test` UB/assertion panic lines into `CARGO_CAREFUL_UB_OR_PANIC` findings.
#[must_use]
pub(crate) fn parse_careful_output(root: &Path, raw: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    for line in raw.lines().map(str::trim) {
        if line.contains("unsafe precondition(s) violated")
            || line.contains("misaligned pointer dereference")
            || line.contains("panicked at")
        {
            let (file, line_no) = extract_rust_file_line(root, line);
            out.push(Finding {
                rule_id: "CARGO_CAREFUL_UB_OR_PANIC".to_string(),
                lang: Lang::Rust,
                layer: Layer::RuntimeD2,
                severity: Severity::Error,
                file,
                line: line_no,
                what: format!("cargo-careful detected runtime UB or assertion failure: {line}"),
                why: "Extra std debug assertions caught undefined behavior or violated preconditions.".to_string(),
                fix: "Fix the unsafe invariant or bounds/alignment error and re-run `cargo careful test --workspace`.".to_string(),
                snippet: line.to_string(),
            });
        }
    }
    out
}

fn parse_line_num(raw: &str) -> usize {
    let mut acc = 0usize;
    let mut saw_digit = false;
    for b in raw.trim().bytes() {
        if b.is_ascii_digit() {
            saw_digit = true;
            acc = acc.saturating_mul(10).saturating_add(usize::from(b - b'0'));
        } else {
            break;
        }
    }
    if saw_digit && acc > 0 { acc } else { 1 }
}

fn extract_rust_file_line(root: &Path, line: &str) -> (String, usize) {
    for tok in line.split_whitespace() {
        let trimmed = tok.trim_matches(|c: char| matches!(c, ',' | '\'' | '"' | '(' | ')' | ':'));
        if let Some(rs_idx) = trimmed.find(".rs:") {
            let file = normalize_path(root, &trimmed[..rs_idx + 3]);
            let rest = &trimmed[rs_idx + 4..];
            let num_str = rest.split(':').next().unwrap_or("1");
            let line_no = parse_line_num(num_str);
            return (file, line_no);
        }
    }
    (".".to_string(), 1)
}

fn collect_rust_anything_findings(root: &Path) -> Vec<Finding> {
    if let Some((_, p)) = resolve_state_file(root, "rust-anything.json")
        && let Ok(raw) = fs::read_to_string(p)
    {
        return parse_rust_anything_output(root, &raw);
    }
    let has_marker =
        root.join(".rust-anything").exists() || root.join("rust-anything.toml").is_file();
    if !has_marker
        || !env_flag("DEEP_FINDINGS")
        || probe_tool("rust-anything", "--version", root).is_none()
    {
        return Vec::new();
    }
    let Some(out) = run_nonzero_command(
        "rust-anything",
        &["obligations", ".", "--check"],
        root,
        TOOL_TIMEOUT_MS,
    ) else {
        return Vec::new();
    };
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    parse_rust_anything_output(root, &combined)
}

/// Parses `rust-anything` JSON or CLI obligations/diff output into `RUST_ANYTHING_*` findings.
#[must_use]
pub(crate) fn parse_rust_anything_output(root: &Path, raw: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    if let Some(val) = parse_json_value(raw)
        && let Some(items) = extract_items_array(
            &val,
            &[
                "gaps",
                "obligations",
                "diffs",
                "findings",
                "diagnostics",
                "issues",
            ],
        )
    {
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let kind = first_str(obj, &["rule_id", "rule", "code", "kind", "status"])
                .unwrap_or("OBLIGATION_GAP");
            let file = first_str(obj, &["file", "path", "crate"])
                .map_or_else(|| ".".to_string(), |p| normalize_path(root, p));
            let line = extract_line_number(obj);
            let severity =
                first_str(obj, &["severity", "level"]).map_or(Severity::Error, parse_severity);
            let msg = first_str(obj, &["message", "summary", "what"])
                .unwrap_or("Rust port differs from recorded original behavior");
            let why = companion_why(obj).unwrap_or_else(|| {
                "Incremental Rust port does not yet match all recorded original behavior or obligations."
                    .to_string()
            });
            let fix = companion_fix(obj).unwrap_or_else(|| {
                "Run `rust-anything diff` to inspect behavioral mismatches and re-run `rust-anything obligations . --check`."
                    .to_string()
            });
            out.push(Finding {
                rule_id: normalize_rule_id("RUST_ANYTHING_", kind),
                lang: Lang::Rust,
                layer: Layer::RuntimeD2,
                severity,
                file,
                line,
                what: format!("rust-anything: {msg}"),
                why,
                fix,
                snippet: msg.to_string(),
            });
        }
        return out;
    }
    for line in raw.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.contains("FAIL") || line.contains("mismatch") || line.contains("gap") {
            out.push(Finding {
                rule_id: "RUST_ANYTHING_OBLIGATION_GAP".to_string(),
                lang: Lang::Rust,
                layer: Layer::RuntimeD2,
                severity: Severity::Error,
                file: ".".to_string(),
                line: 1,
                what: format!("rust-anything: {line}"),
                why: "Incremental Rust port has an unresolved obligation or behavioral mismatch."
                    .to_string(),
                fix: "Run `rust-anything diff` and resolve remaining gaps before cutover."
                    .to_string(),
                snippet: line.to_string(),
            });
            break;
        }
    }
    out
}

fn collect_fast_anything_findings(root: &Path) -> Vec<Finding> {
    if let Some((_, p)) = resolve_state_file(root, "fast-anything.json")
        && let Ok(raw) = fs::read_to_string(p)
    {
        return parse_fast_anything_json(root, &raw);
    }
    let has_marker =
        root.join(".fast-anything").exists() || root.join("fast-anything.json").is_file();
    if !has_marker
        || !env_flag("DEEP_FINDINGS")
        || probe_tool("fast-anything", "--version", root).is_none()
    {
        return Vec::new();
    }
    let Some(stdout) = run_json_companion(
        root,
        &JsonCompanionSpec {
            probe_program: "fast-anything",
            help_args: &["context", "--help"],
            json_flag: "--json",
            run_program: "fast-anything",
            run_args: &["context", "--json"],
            timeout_ms: TOOL_TIMEOUT_MS,
        },
    ) else {
        return Vec::new();
    };
    parse_fast_anything_json(root, &stdout)
}

/// Parses `fast-anything context --json` / `check --json` hotspots and regressions into `FAST_ANYTHING_*` findings.
#[must_use]
pub(crate) fn parse_fast_anything_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let Some(items) = extract_items_array(
        &val,
        &[
            "hotspots",
            "findings",
            "regressions",
            "diagnostics",
            "issues",
        ],
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let kind = first_str(obj, &["rule_id", "rule", "code", "kind"]).unwrap_or("HOTSPOT");
        let file = first_str(obj, &["file", "path"])
            .map_or_else(|| ".".to_string(), |p| normalize_path(root, p));
        let line = extract_line_number(obj);
        let msg = first_str(obj, &["summary", "message", "function", "what"])
            .unwrap_or("Performance hotspot or regression detected");
        let is_regression = kind.eq_ignore_ascii_case("regression");
        let severity = first_str(obj, &["severity", "level"]).map_or(
            if is_regression {
                Severity::Error
            } else {
                Severity::Warning
            },
            parse_severity,
        );
        let why = companion_why(obj).unwrap_or_else(|| {
            "Measured runtime or memory bottleneck identified by fast-anything profiling."
                .to_string()
        });
        let fix = companion_fix(obj).unwrap_or_else(|| {
            "Run `fast-anything plan --auto` or test a verified optimization in a private copy."
                .to_string()
        });
        let lang = infer_lang_from_path(&file);
        out.push(Finding {
            rule_id: normalize_rule_id("FAST_ANYTHING_", kind),
            lang,
            layer: Layer::RuntimeD2,
            severity,
            file,
            line,
            what: format!("fast-anything ({kind}): {msg}"),
            why,
            fix,
            snippet: msg.to_string(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_llvm_cov_mutants_careful_rust_anything_and_fast_anything() {
        let cov = r#"{"data": [{"files": [{"filename": "/repo/src/parser.rs", "summary": {"lines": {"percent": 62.5}}}]}]}"#;
        let cf = parse_llvm_cov_json(Path::new("/repo"), cov, 80.0);
        assert_eq!(cf.len(), 1);
        assert_eq!(cf[0].rule_id, "CARGO_LLVM_COV_LOW_COVERAGE");
        assert_eq!(cf[0].file, "src/parser.rs");

        let mutants = "src/calc.rs:19:5: replace + with - in add\n";
        let mf = parse_mutants_missed_txt(Path::new("/repo"), mutants);
        assert_eq!(mf.len(), 1);
        assert_eq!(mf[0].rule_id, "CARGO_MUTANTS_MISSED_MUTANT");
        assert_eq!(mf[0].line, 19);

        let careful = "thread 't' panicked at src/raw.rs:77:9:\nunsafe precondition(s) violated: slice::from_raw_parts requires non-null";
        let crf = parse_careful_output(Path::new("/repo"), careful);
        assert!(!crf.is_empty());
        assert_eq!(crf[0].rule_id, "CARGO_CAREFUL_UB_OR_PANIC");

        let ra = r#"{"gaps": [{"kind": "replay_mismatch", "file": "crates/port/src/lib.rs", "message": "case 12 diverged"}]}"#;
        let raf = parse_rust_anything_output(Path::new("/repo"), ra);
        assert_eq!(raf.len(), 1);
        assert_eq!(raf[0].rule_id, "RUST_ANYTHING_REPLAY_MISMATCH");

        let fa = r#"{"hotspots": [{"kind": "hotspot", "file": "src/engine.ts", "line": 88, "summary": "getEnumValues takes 41.4% CPU"}]}"#;
        let faf = parse_fast_anything_json(Path::new("/repo"), fa);
        assert_eq!(faf.len(), 1);
        assert_eq!(faf[0].rule_id, "FAST_ANYTHING_HOTSPOT");
        assert_eq!(faf[0].line, 88);
    }

    #[test]
    fn preserves_future_fields_and_companion_guidance_in_deep_tools() {
        let ra = r#"banner line
        {
            "schema": 2,
            "diagnostics": [{
                "rule": "future_parity_drift",
                "file": "crates/port/src/codec.rs",
                "line": 55,
                "severity": "warning",
                "message": "Rounding differs on NaN",
                "why": "IEEE-754 tie-breaking diverges from baseline.",
                "fix": "Match upstream round_ties_even."
            }]
        }"#;
        let raf = parse_rust_anything_output(Path::new("/repo"), ra);
        assert_eq!(raf.len(), 1);
        assert_eq!(raf[0].rule_id, "RUST_ANYTHING_FUTURE_PARITY_DRIFT");
        assert_eq!(raf[0].severity, Severity::Warning);
        assert_eq!(raf[0].line, 55);
        assert_eq!(raf[0].why, "IEEE-754 tie-breaking diverges from baseline.");
        assert_eq!(raf[0].fix, "Match upstream round_ties_even.");

        let fa = r#"{
            "diagnostics": [{
                "code": "future_alloc_spike",
                "file": "src/engine.ts",
                "line": 41,
                "severity": "error",
                "summary": "Per-iteration buffer allocation",
                "rationale": "Allocates 12 MiB/s on hot path.",
                "suggestion": "Hoist reusable buffer outside loop."
            }]
        }"#;
        let faf = parse_fast_anything_json(Path::new("/repo"), fa);
        assert_eq!(faf.len(), 1);
        assert_eq!(faf[0].rule_id, "FAST_ANYTHING_FUTURE_ALLOC_SPIKE");
        assert_eq!(faf[0].lang, Lang::TypeScript);
        assert_eq!(faf[0].severity, Severity::Error);
        assert_eq!(faf[0].why, "Allocates 12 MiB/s on hot path.");
        assert_eq!(faf[0].fix, "Hoist reusable buffer outside loop.");
    }
}
