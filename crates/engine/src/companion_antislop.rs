//! Full `anti-slop` (`miqdadbadjuber/anti-slop` v4.1+) companion integration.
//!
//! 1. Ingests unresolved `R-01..R-40` and `Delivery Gate` findings from the latest
//!    `anti-slop/audit-*.md` Mode 2 report into `Layer::AiAuditA1` (`ANTISLOP_*`).
//! 2. Detects UI/web/copy projects (HTML/CSS/JSX/TSX/Vue/Svelte/Astro/Next/Vite/Tailwind)
//!    and surfaces a helpful `ANTISLOP_MISSING_DESIGN_MD` guidance finding when UI files exist
//!    without a `DESIGN.md` direction file (rule R-37).
//! 3. Discovers installed `anti-slop` plugin/skill locations (project + Antigravity/Claude/Codex/Cursor
//!    global plugin paths), reads its `VERSION` file, and locates `skills/antislop-human/contrast-check.py`
//!    for `unsloppy doctor` and WCAG 2.x contrast verification.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use unsloppy_schema::types::{Finding, Layer, Severity};

use crate::companions::antislop_parse::{parse_antislop_audit_md, parse_antislop_json};
use crate::scheduler::{SchedulerTelemetry, StepScheduler};

/// Discovered `anti-slop` installation details for `unsloppy doctor` and checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AntislopInstall {
    pub(crate) scope: &'static str,
    pub(crate) location: String,
    pub(crate) version: Option<String>,
    pub(crate) contrast_script: Option<PathBuf>,
    pub(crate) saved_mode: Option<String>,
    pub(crate) warnings: Vec<String>,
}

/// Detects an installed `anti-slop` skill or plugin (project or global, including Antigravity plugin dir).
#[must_use]
pub(crate) fn detect_antislop_install(root: &Path) -> Option<AntislopInstall> {
    let mut warnings = Vec::new();
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    let saved_mode = home
        .as_deref()
        .and_then(|h| read_saved_antislop_mode(h, &mut warnings));

    let project_markers = [
        ".agents/skills/antislop/SKILL.md",
        ".claude/skills/antislop/SKILL.md",
        ".cursor/skills/antislop/SKILL.md",
        ".codex/skills/antislop/SKILL.md",
        "skills/antislop/SKILL.md",
        "antislop.md",
    ];
    if let Some(found) = project_markers.iter().find(|rel| root.join(rel).is_file()) {
        let base_dir = root.join(found).parent().map(Path::to_path_buf);
        let version = base_dir
            .as_deref()
            .and_then(|d| read_version_near(d, &mut warnings))
            .or_else(|| read_version_near(root, &mut warnings));
        let contrast_script = find_contrast_script(root, base_dir.as_deref());
        return Some(AntislopInstall {
            scope: "project",
            location: (*found).to_string(),
            version,
            contrast_script,
            saved_mode,
            warnings,
        });
    }

    if let Some(ref home_path) = home {
        let global_candidates = [
            home_path.join(".gemini/config/plugins/antislop/skills/antislop/SKILL.md"),
            home_path.join(".gemini/config/plugins/antislop/antislop.md"),
            home_path.join(".agents/skills/antislop/SKILL.md"),
            home_path.join(".claude/skills/antislop/SKILL.md"),
            home_path.join(".codex/skills/antislop/SKILL.md"),
            home_path.join(".cursor/skills/antislop/SKILL.md"),
            home_path.join(".config/antislop/settings.json"),
        ];
        if let Some(found) = global_candidates.iter().find(|p| p.is_file()) {
            let parent = found.parent();
            let plugin_root = home_path.join(".gemini/config/plugins/antislop");
            let version = parent
                .and_then(|d| read_version_near(d, &mut warnings))
                .or_else(|| read_version_near(&plugin_root, &mut warnings));
            let contrast_script = find_contrast_script(&plugin_root, parent);
            return Some(AntislopInstall {
                scope: "global",
                location: found.display().to_string(),
                version,
                contrast_script,
                saved_mode,
                warnings,
            });
        }
    }

    None
}

fn read_version_near(dir: &Path, warnings: &mut Vec<String>) -> Option<String> {
    for candidate in [
        dir.join("VERSION"),
        dir.join("skills/antislop/VERSION"),
        dir.join("package.json"),
    ] {
        if !candidate.is_file() {
            continue;
        }
        let raw = match fs::read_to_string(&candidate) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => {
                warnings.push(format!(
                    "could not read anti-slop version '{}': {err}",
                    candidate.display()
                ));
                continue;
            }
        };
        if candidate.file_name().and_then(|n| n.to_str()) == Some("package.json") {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
                && let Some(ver) = val.get("version").and_then(serde_json::Value::as_str)
            {
                let trimmed = ver.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        } else {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn find_contrast_script(base: &Path, nearby: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = vec![
        base.join("skills/antislop-human/contrast-check.py"),
        base.join(".agents/skills/antislop-human/contrast-check.py"),
        base.join(".claude/skills/antislop-human/contrast-check.py"),
    ];
    if let Some(dir) = nearby {
        candidates.push(dir.join("contrast-check.py"));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("antislop-human/contrast-check.py"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn read_saved_antislop_mode(home: &Path, warnings: &mut Vec<String>) -> Option<String> {
    let settings = home.join(".config/antislop/settings.json");
    let raw = match fs::read_to_string(&settings) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Err(err) => {
            warnings.push(format!("could not read '{}': {err}", settings.display()));
            return None;
        }
    };
    let val: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(val) => val,
        Err(err) => {
            warnings.push(format!(
                "ignoring malformed anti-slop settings '{}': {err}",
                settings.display()
            ));
            return None;
        }
    };
    let mode = val.get("mode")?.as_str()?.trim();
    if matches!(mode, "during" | "after" | "ask") {
        Some(mode.to_string())
    } else {
        None
    }
}

/// Returns `true` when `root` clearly contains a UI / web frontend project where `antislop` R-37 (`DESIGN.md`) applies.
#[must_use]
pub(crate) fn is_ui_web_project(root: &Path) -> bool {
    let ui_markers = [
        "next.config.js",
        "next.config.mjs",
        "next.config.ts",
        "vite.config.ts",
        "vite.config.js",
        "vite.config.mjs",
        "astro.config.mjs",
        "astro.config.ts",
        "svelte.config.js",
        "nuxt.config.ts",
        "tailwind.config.js",
        "tailwind.config.ts",
        "index.html",
    ];
    if ui_markers.iter().any(|rel| root.join(rel).is_file()) {
        return true;
    }
    let pkg = root.join("package.json");
    if let Ok(raw) = fs::read_to_string(&pkg)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        for section in ["dependencies", "devDependencies"] {
            if let Some(obj) = val.get(section).and_then(serde_json::Value::as_object) {
                for fw in [
                    "react",
                    "react-dom",
                    "next",
                    "vue",
                    "svelte",
                    "astro",
                    "solid-js",
                    "tailwindcss",
                    "@tailwindcss/vite",
                ] {
                    if obj.contains_key(fw) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Collects unresolved findings from the latest `anti-slop/audit-*.md` report in `root`,
/// plus R-37 `DESIGN.md` direction guidance for UI/web projects.
#[must_use]
pub(crate) fn collect_antislop_findings(root: &Path) -> Vec<Finding> {
    let mut findings = Vec::new();
    match find_latest_audit_report(root) {
        Ok(Some((rel_report, path))) => match fs::read_to_string(&path) {
            Ok(raw) => {
                findings.extend(parse_antislop_report(root, &rel_report, &raw));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => findings.push(Finding {
                rule_id: "ANTISLOP_AUDIT_READ_ERROR".to_string(),
                lang: unsloppy_schema::types::Lang::Agnostic,
                layer: Layer::AiAuditA1,
                severity: Severity::Warning,
                file: rel_report,
                line: 1,
                what: format!("Could not read anti-slop audit report: {err}."),
                why:
                    "Unreadable anti-slop audit files hide unresolved A1 UI/accessibility findings."
                        .to_string(),
                fix: "Fix file permissions or regenerate the report with `/antislop`.".to_string(),
                snippet: "anti-slop".to_string(),
            }),
        },
        Ok(None) => {}
        Err(err) => findings.push(Finding {
            rule_id: "ANTISLOP_AUDIT_READ_ERROR".to_string(),
            lang: unsloppy_schema::types::Lang::Agnostic,
            layer: Layer::AiAuditA1,
            severity: Severity::Warning,
            file: "anti-slop".to_string(),
            line: 1,
            what: format!("Could not list anti-slop audit directory: {err}."),
            why: "Unreadable anti-slop directory hides unresolved A1 UI/accessibility findings."
                .to_string(),
            fix: "Fix directory permissions on `anti-slop/` before re-running `unsloppy check`."
                .to_string(),
            snippet: "anti-slop".to_string(),
        }),
    }

    if is_ui_web_project(root)
        && !root.join("DESIGN.md").is_file()
        && !root.join("design.md").is_file()
        && !root.join("docs/DESIGN.md").is_file()
    {
        findings.push(Finding {
            rule_id: "ANTISLOP_R_37".to_string(),
            lang: unsloppy_schema::types::Lang::TypeScript,
            layer: Layer::AiAuditA1,
            severity: Severity::Warning,
            file: "package.json".to_string(),
            line: 1,
            what: "UI/web project has no DESIGN.md direction file (antislop R-37).".to_string(),
            why: "antislop is a filter, not a style guide: without DESIGN.md, UI edits drift toward generic AI defaults or sterile drafts.".to_string(),
            fix: "Create DESIGN.md at the repository root defining identity, palette, typography, and layout dials (or disable ANTISLOP_R_37 in unsloppy.toml).".to_string(),
            snippet: "R-37".to_string(),
        });
    }

    findings
}

/// Runs anti-slop report ingestion using batched `StepScheduler` workers when multiple audit reports
/// are present, falling back cleanly to single-report ingestion otherwise.
#[must_use]
pub(crate) fn collect_antislop_findings_batched(
    root: &Path,
    scheduler: StepScheduler,
) -> (Vec<Finding>, SchedulerTelemetry) {
    let audit_dir = root.join("anti-slop");
    let reports = list_audit_reports(&audit_dir);
    if reports.len() > 1 {
        let report_rels: Vec<String> = reports.into_iter().map(|(rel, _)| rel).collect();
        return scheduler.run_batched_file_step("companion_antislop", &report_rels, 2, |batch| {
            let mut out = Vec::new();
            for rel in batch {
                if let Ok(raw) = fs::read_to_string(root.join(rel)) {
                    out.extend(parse_antislop_report(root, rel, &raw));
                }
            }
            out
        });
    }
    (
        collect_antislop_findings(root),
        SchedulerTelemetry::default(),
    )
}

fn parse_antislop_report(root: &Path, rel_report: &str, raw: &str) -> Vec<Finding> {
    if rel_report.ends_with(".json") {
        parse_antislop_json(root, rel_report, raw)
    } else {
        parse_antislop_audit_md(root, rel_report, raw)
    }
}

fn collect_sorted_audit_reports(entries: fs::ReadDir) -> Vec<(String, PathBuf)> {
    let mut reports: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with("audit-") && (name.ends_with(".md") || name.ends_with(".json")) {
                Some((format!("anti-slop/{name}"), entry.path()))
            } else {
                None
            }
        })
        .collect();
    reports.sort_by(|a, b| a.0.cmp(&b.0));
    reports
}

fn list_audit_reports(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    collect_sorted_audit_reports(entries)
}

fn find_latest_audit_report(root: &Path) -> io::Result<Option<(String, PathBuf)>> {
    let dir = root.join("anti-slop");
    if !dir.is_dir() {
        return Ok(None);
    }
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    Ok(collect_sorted_audit_reports(entries).pop())
}

#[cfg(test)]
mod tests {
    use unsloppy_schema::types::Lang;

    use super::*;

    #[test]
    fn parses_unresolved_antislop_findings_and_skips_resolved_items() {
        let md = r#"
# Anti-Slop Audit Report

1. [HIGH] Hard Gate R-02 in `src/components/Hero.tsx:42` — generic purple gradient card without purpose
2. [MEDIUM] Purpose-Gate R-25 in `src/styles/theme.css:18` — #777777 on #ffffff fails 4.5:1 AA contrast
3. [HIGH] R-05 in `src/old.tsx:10` — [FIXED] removed redundant decorative badge
- [x] R-09 in `src/done.tsx:3` — fixed contrast ratio
| Delivery Gate | FAIL | Missing DESIGN.md direction |
"#;
        let parsed =
            parse_antislop_audit_md(Path::new("/repo"), "anti-slop/audit-001-2026-12-19.md", md);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].rule_id, "ANTISLOP_R_02");
        assert_eq!(parsed[0].severity, Severity::Error);
        assert_eq!(parsed[0].file, "src/components/Hero.tsx");
        assert_eq!(parsed[0].line, 42);
        assert_eq!(parsed[0].lang, Lang::TypeScript);

        assert_eq!(parsed[1].rule_id, "ANTISLOP_R_25");
        assert_eq!(parsed[1].severity, Severity::Warning);
        assert!(parsed[1].fix.contains("contrast-check.py"));

        assert_eq!(parsed[2].rule_id, "ANTISLOP_DELIVERY_GATE");
        assert_eq!(parsed[2].severity, Severity::Error);
    }

    #[test]
    fn parses_future_antislop_rule_ids_and_json_reports_with_companion_guidance() {
        let md = "\
1. [HIGH] R99_FUTURE in `src/pages/Home.tsx:12` | Why: New motion accessibility constraint | Fix: Respect prefers-reduced-motion\n\
2. [MEDIUM] C-5 in `src/pages/Pricing.tsx:8` | Unverified claim\n\
3. [HIGH] ANTISLOP_R101_CUSTOM in `src/ui/Modal.tsx:33` | Missing escape close\n";
        let md_parsed = parse_antislop_audit_md(Path::new("/repo"), "anti-slop/audit-002.md", md);
        assert_eq!(md_parsed.len(), 3);
        assert_eq!(md_parsed[0].rule_id, "ANTISLOP_R99_FUTURE");
        assert_eq!(md_parsed[0].why, "New motion accessibility constraint");
        assert_eq!(md_parsed[0].fix, "Respect prefers-reduced-motion");
        assert_eq!(md_parsed[1].rule_id, "ANTISLOP_C_5");
        assert_eq!(md_parsed[2].rule_id, "ANTISLOP_R101_CUSTOM");

        let json = r#"{
            "schema_version": 5,
            "findings": [
                {
                    "rule": "R99_FUTURE",
                    "severity": "error",
                    "file": "src/pages/Home.tsx",
                    "line": 12,
                    "message": "Motion runs without reduced-motion guard",
                    "why": "Continuous animation causes vestibular discomfort.",
                    "suggestion": "Disable non-essential keyframes under prefers-reduced-motion.",
                    "url": "https://example.invalid/antislop/r99",
                    "extra_future_field": true
                },
                {
                    "rule": "R-02",
                    "status": "fixed",
                    "file": "src/pages/Done.tsx",
                    "line": 4,
                    "message": "Already resolved"
                }
            ]
        }"#;
        let json_parsed = parse_antislop_json(Path::new("/repo"), "anti-slop/audit-002.json", json);
        assert_eq!(json_parsed.len(), 1);
        assert_eq!(json_parsed[0].rule_id, "ANTISLOP_R99_FUTURE");
        assert_eq!(json_parsed[0].severity, Severity::Error);
        assert_eq!(
            json_parsed[0].why,
            "Continuous animation causes vestibular discomfort."
        );
        assert!(json_parsed[0].fix.contains("prefers-reduced-motion"));
        assert!(
            json_parsed[0]
                .fix
                .contains("https://example.invalid/antislop/r99")
        );
    }

    #[test]
    fn detects_ui_project_missing_design_md_and_stays_quiet_when_present() {
        use std::collections::hash_map::RandomState;
        use std::hash::BuildHasher;

        let entropy = RandomState::new().hash_one(("antislop-ui", std::process::id()));
        let dir = std::env::temp_dir().join(format!(
            "unsloppy-antislop-ui-{}-{entropy:x}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create test directory");
        fs::write(
            dir.join("package.json"),
            r#"{"name":"web","dependencies":{"react":"19.0.0"}}"#,
        )
        .expect("write test fixture file");

        assert!(is_ui_web_project(&dir));
        let missing = collect_antislop_findings(&dir);
        assert!(missing.iter().any(|f| f.rule_id == "ANTISLOP_R_37"));

        fs::write(dir.join("DESIGN.md"), "# Visual Direction\n").expect("write test fixture file");
        let clean = collect_antislop_findings(&dir);
        assert!(clean.is_empty());

        if let Err(err) = fs::remove_dir_all(&dir) {
            assert_eq!(err.kind(), io::ErrorKind::NotFound);
        }
    }
}
