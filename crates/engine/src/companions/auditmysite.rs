//! Optional `auditmysite` SARIF 2.1.0 ingestion and live-URL gate step.
//!
//! Never runs `cargo install auditmysite` and never nags in `unsloppy doctor`.
//! Auto-ingests `.unsloppy/auditmysite.sarif` (or configured `report` path) during `check`/`gate`,
//! and optionally executes `auditmysite <url> -f sarif -o <tmp> --report-mode --quiet` during `gate`
//! when `[auditmysite]` targets are configured in `unsloppy.toml` and `auditmysite` is on `PATH`.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use serde_json::Value;
use unsloppy_schema::types::{
    AuditmysiteConfig, CompanionState, Finding, Lang, Layer, Phase, RepoConfig, Severity, Status,
    StepResult,
};
use unsloppy_sys::{binary_exists_on_path, run_command_bounded};

use crate::step_exec::should_skip_step;

pub(crate) const DEFAULT_AUDITMYSITE_SARIF: &str = ".unsloppy/auditmysite.sarif";
const AUDITMYSITE_TIMEOUT_MS: u64 = 120_000;

fn remove_temp_sarif(path: &Path) {
    if let Err(err) = fs::remove_file(path)
        && err.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!(
            "unsloppy: failed to remove temporary SARIF '{}': {err}",
            path.display()
        );
    }
}

/// Resolves the configured or default `.unsloppy/auditmysite.sarif` path inside `root`.
#[must_use]
pub(crate) fn resolve_sarif_report_path(
    root: &Path,
    config: &RepoConfig,
) -> Option<(String, PathBuf)> {
    let raw_rel = config
        .auditmysite
        .as_ref()
        .and_then(|c| c.report.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_AUDITMYSITE_SARIF);
    let rel_path = Path::new(raw_rel);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        return None;
    }
    let joined = root.join(rel_path);
    joined
        .is_file()
        .then(|| (raw_rel.replace('\\', "/"), joined))
}

/// Ingests an existing `.unsloppy/auditmysite.sarif` (or configured `report`) when present.
#[must_use]
pub(crate) fn collect_cached_auditmysite_findings(
    root: &Path,
    config: &RepoConfig,
) -> (Vec<Finding>, CompanionState) {
    if let Some((rel, abs)) = resolve_sarif_report_path(root, config) {
        let Ok(raw) = fs::read_to_string(&abs) else {
            return (
                Vec::new(),
                CompanionState::Skipped {
                    reason: format!("unreadable `{rel}`"),
                },
            );
        };
        let findings = parse_auditmysite_sarif(&raw, &rel);
        return (findings, CompanionState::Cached);
    }
    if has_configured_targets(config) {
        return (
            Vec::new(),
            CompanionState::Skipped {
                reason: "gate-only (no cached SARIF report)".to_string(),
            },
        );
    }
    (
        Vec::new(),
        CompanionState::Skipped {
            reason: "no auditmysite URLs or cached report configured".to_string(),
        },
    )
}

/// Returns `true` when `[auditmysite]` targets are configured and `auditmysite` is on `PATH`.
#[must_use]
pub(crate) fn should_run_auditmysite_gate(
    config: &RepoConfig,
    phase: Phase,
    skip_steps: &[String],
) -> bool {
    phase != Phase::PreCommit
        && !should_skip_step(skip_steps, "auditmysite", "auditmysite")
        && has_configured_targets(config)
        && binary_exists_on_path("auditmysite")
}

fn has_configured_targets(config: &RepoConfig) -> bool {
    config.auditmysite.as_ref().is_some_and(|am| {
        am.urls.iter().any(|u| !u.trim().is_empty())
            || am.sitemap.as_deref().is_some_and(|s| !s.trim().is_empty())
    })
}

/// Builds CLI arguments for one `auditmysite` invocation.
#[must_use]
pub(crate) fn build_auditmysite_args(
    target_url: Option<&str>,
    out_path: &Path,
    cfg: &AuditmysiteConfig,
) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(url) = target_url {
        args.push(url.to_string());
    } else if let Some(ref sitemap) = cfg.sitemap
        && !sitemap.trim().is_empty()
    {
        args.push("--sitemap".to_string());
        args.push(sitemap.trim().to_string());
    }
    args.extend([
        "-f".to_string(),
        "sarif".to_string(),
        "-o".to_string(),
        out_path.to_string_lossy().into_owned(),
        "--report-mode".to_string(),
        "--quiet".to_string(),
    ]);
    if let Some(ref level) = cfg.level
        && !level.trim().is_empty()
    {
        args.push("--level".to_string());
        args.push(level.trim().to_string());
    }
    if !cfg.modules.is_empty() {
        args.push("--modules".to_string());
        args.push(cfg.modules.join(","));
    }
    if let Some(ref interactive) = cfg.interactive
        && !interactive.trim().is_empty()
    {
        args.push("--interactive".to_string());
        args.push(interactive.trim().to_string());
    }
    if let Some(ref browser_path) = cfg.browser_path
        && !browser_path.trim().is_empty()
    {
        args.push("--browser-path".to_string());
        args.push(browser_path.trim().to_string());
    }
    args
}

/// Runs `auditmysite` across configured URLs/sitemap during `unsloppy gate`.
#[must_use]
pub(crate) fn run_auditmysite_gate_step(
    root: &Path,
    config: &RepoConfig,
) -> (StepResult, Vec<Finding>) {
    let start = Instant::now();
    let Some(ref cfg) = config.auditmysite else {
        return (
            StepResult {
                name: "auditmysite".to_string(),
                layer: Layer::RuntimeD2,
                status: Status::Pass,
                duration_ms: 0,
                summary: "Skipped `auditmysite` (no [auditmysite] URLs configured)".to_string(),
                details: Vec::new(),
                test_counts: None,
            },
            Vec::new(),
        );
    };

    let targets: Vec<Option<&str>> = if cfg.urls.iter().any(|u| !u.trim().is_empty()) {
        cfg.urls
            .iter()
            .map(|u| u.trim())
            .filter(|u| !u.is_empty())
            .map(Some)
            .collect()
    } else if cfg.sitemap.as_deref().is_some_and(|s| !s.trim().is_empty()) {
        vec![None]
    } else {
        Vec::new()
    };

    let mut all_findings = Vec::new();
    let mut exec_errors = Vec::new();
    let pid = std::process::id();

    for (idx, target) in targets.iter().enumerate() {
        let tmp_path = std::env::temp_dir().join(format!("unsloppy-auditmysite-{pid}-{idx}.sarif"));
        let args = build_auditmysite_args(*target, &tmp_path, cfg);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let label = target
            .or(cfg.sitemap.as_deref())
            .unwrap_or(DEFAULT_AUDITMYSITE_SARIF);
        match run_command_bounded("auditmysite", &arg_refs, root, AUDITMYSITE_TIMEOUT_MS) {
            Ok(out) => {
                if let Ok(sarif) = fs::read_to_string(&tmp_path) {
                    all_findings.extend(parse_auditmysite_sarif(&sarif, label));
                } else if !matches!(out.exit_code, Some(0..=2)) {
                    let msg = format!("{}: {} {}", label, out.stderr.trim(), out.stdout.trim());
                    exec_errors.push(msg.trim().to_string());
                }
            }
            Err(err) => exec_errors.push(format!("{label}: {err}")),
        }
        remove_temp_sarif(&tmp_path);
    }

    let duration_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let (error_count, warning_count) =
        unsloppy_report::render::count_finding_severities(&all_findings);

    let (status, summary, details) = if !exec_errors.is_empty() {
        (
            Status::Fail,
            format!(
                "`auditmysite` execution failed across {} target(s)",
                targets.len()
            ),
            exec_errors,
        )
    } else if error_count > 0 {
        let details = all_findings
            .iter()
            .take(12)
            .map(|f| format!("{} ({}:{}): {}", f.rule_id, f.file, f.line, f.what))
            .collect();
        (
            Status::Fail,
            format!(
                "`auditmysite` reported {error_count} error(s) and {warning_count} warning(s) across {} target(s)",
                targets.len()
            ),
            details,
        )
    } else {
        (
            Status::Pass,
            format!(
                "`auditmysite` passed {} target(s) ({warning_count} advisory warning(s))",
                targets.len()
            ),
            Vec::new(),
        )
    };

    (
        StepResult {
            name: "auditmysite".to_string(),
            layer: Layer::RuntimeD2,
            status,
            duration_ms,
            summary,
            details,
            test_counts: None,
        },
        all_findings,
    )
}

/// Parses an `auditmysite` SARIF 2.1.0 JSON report into `AUDITMYSITE_*` findings.
#[must_use]
pub(crate) fn parse_auditmysite_sarif(raw: &str, fallback_source: &str) -> Vec<Finding> {
    let Ok(root) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(runs) = root.get("runs").and_then(Value::as_array) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for run in runs {
        let Some(results) = run.get("results").and_then(Value::as_array) else {
            continue;
        };
        for item in results {
            let Some(finding) = parse_sarif_result(item, fallback_source) else {
                continue;
            };
            out.push(finding);
        }
    }
    out
}

fn parse_sarif_result(item: &Value, fallback_source: &str) -> Option<Finding> {
    let raw_rule = item.get("ruleId").and_then(Value::as_str)?.trim();
    if raw_rule.is_empty() {
        return None;
    }
    let rule_id = normalize_auditmysite_rule(raw_rule);
    let props = item.get("properties");
    let level = item
        .get("level")
        .and_then(Value::as_str)
        .unwrap_or("warning");
    let outcome = props
        .and_then(|p| p.get("outcome"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let prop_sev = props
        .and_then(|p| p.get("severity"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if outcome.eq_ignore_ascii_case("pass") || level.eq_ignore_ascii_case("none") {
        return None;
    }
    let severity = if level.eq_ignore_ascii_case("error")
        || outcome.eq_ignore_ascii_case("fail")
        || matches!(
            prop_sev.to_ascii_lowercase().as_str(),
            "critical" | "high" | "error"
        ) {
        Severity::Error
    } else {
        Severity::Warning
    };

    let msg = item
        .get("message")
        .and_then(|m| m.get("text"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Accessibility or auditmysite finding reported.")
        .to_string();

    let first_loc = item
        .get("locations")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first());
    let phys = first_loc.and_then(|l| l.get("physicalLocation"));
    let line = phys
        .and_then(|p| p.get("region"))
        .and_then(|r| r.get("startLine"))
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0)
        .unwrap_or(1);

    let page_url = props
        .and_then(|p| p.get("pageUrl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let artifact_uri = phys
        .and_then(|p| p.get("artifactLocation"))
        .and_then(|a| a.get("uri"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let file = artifact_uri
        .or(page_url)
        .unwrap_or(fallback_source)
        .to_string();

    let selector = props
        .and_then(|p| p.get("selector"))
        .and_then(Value::as_str)
        .or_else(|| {
            first_loc
                .and_then(|l| l.get("logicalLocations"))
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|ll| ll.get("name"))
                .and_then(Value::as_str)
        })
        .map(str::trim)
        .unwrap_or("")
        .to_string();

    let page_note = page_url.map_or_else(String::new, |u| format!(" on {u}"));
    let sev_note = if prop_sev.is_empty() { level } else { prop_sev };
    let why = format!("auditmysite `{raw_rule}` ({sev_note}){page_note}.");
    let fix = format!("Resolve `{raw_rule}` on the targeted DOM element or page configuration.");

    Some(Finding {
        rule_id,
        lang: Lang::TypeScript,
        layer: Layer::RuntimeD2,
        severity,
        file,
        line,
        what: msg,
        why,
        fix,
        snippet: selector,
    })
}

fn normalize_auditmysite_rule(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 12);
    let mut prev_us = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_uppercase());
            prev_us = false;
        } else if !prev_us && !out.is_empty() {
            out.push('_');
            prev_us = true;
        }
    }
    let trimmed = out.trim_end_matches('_');
    if let Some(rest) = trimmed.strip_prefix("AUDITMYSITE_") {
        format!("AUDITMYSITE_{rest}")
    } else {
        format!("AUDITMYSITE_{trimmed}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sarif_results_with_selector_and_page_url() {
        let sarif = r#"{
            "version": "2.1.0",
            "runs": [{
                "results": [{
                    "ruleId": "color-contrast",
                    "level": "error",
                    "message": { "text": "Insufficient text contrast ratio 2.4:1" },
                    "locations": [{
                        "logicalLocations": [{ "name": "main > p.muted" }],
                        "physicalLocation": {
                            "artifactLocation": { "uri": "index.html" },
                            "region": { "startLine": 19 }
                        }
                    }],
                    "properties": {
                        "pageUrl": "https://example.local/",
                        "outcome": "fail",
                        "severity": "high",
                        "selector": "main > p.muted"
                    }
                }]
            }]
        }"#;
        let parsed = parse_auditmysite_sarif(sarif, DEFAULT_AUDITMYSITE_SARIF);
        assert_eq!(parsed.len(), 1);
        let f = &parsed[0];
        assert_eq!(f.rule_id, "AUDITMYSITE_COLOR_CONTRAST");
        assert_eq!(f.severity, Severity::Error);
        assert_eq!(f.layer, Layer::RuntimeD2);
        assert_eq!(f.file, "index.html");
        assert_eq!(f.line, 19);
        assert_eq!(f.snippet, "main > p.muted");
        assert!(f.why.contains("https://example.local/"));
    }

    #[test]
    fn skips_cleanly_when_unconfigured_and_builds_sarif_cli_args() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cfg = RepoConfig::default();
        let (findings, state) = collect_cached_auditmysite_findings(tmp.path(), &cfg);
        assert!(findings.is_empty());
        assert_eq!(
            state,
            CompanionState::Skipped {
                reason: "no auditmysite URLs or cached report configured".to_string()
            }
        );

        let am_cfg = AuditmysiteConfig {
            urls: vec!["https://example.local".to_string()],
            report: None,
            level: Some("AA".to_string()),
            modules: vec!["a11y".to_string(), "seo".to_string()],
            interactive: Some("basic".to_string()),
            sitemap: None,
            browser_path: None,
        };
        let args = build_auditmysite_args(
            Some("https://example.local"),
            Path::new("/tmp/out.sarif"),
            &am_cfg,
        );
        assert_eq!(
            args,
            vec![
                "https://example.local",
                "-f",
                "sarif",
                "-o",
                "/tmp/out.sarif",
                "--report-mode",
                "--quiet",
                "--level",
                "AA",
                "--modules",
                "a11y,seo",
                "--interactive",
                "basic",
            ]
        );
    }
}
