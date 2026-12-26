//! Optional external `deslop-please` (v0.3.0+) companion integration across `unsloppy check`, `unsloppy gate`, and `unsloppy doctor`.
//!
//! Translates `unsloppy.toml` settings (`disabled_rules`, Rust feature selection, `rust_target`) and
//! `.deslop-please.allow` into `deslop-please` CLI flags across all 8 supported languages.

use std::collections::BTreeSet;
use std::path::Path;

use core_contract::types::{
    DefaultFeaturesMode, Finding, Lang, Layer, RepoConfig, RustFeatureSelection, Severity, Status,
    StepResult,
};
use core_io::{binary_exists_on_path, probe_tool, run_command_bounded};
use serde_json::Value;

use crate::companion_util::{
    extract_items_array, first_str, first_usize, infer_lang_from_path, normalize_path,
    normalize_rule_id, parse_json_value,
};
use crate::pack::{DoctorCheck, ProbeLevel, missing_tool_step};
use crate::step_exec::{gate_step_timeout_ms, step_from_command_output};

const DESLOP_PLEASE_TIMEOUT_MS: u64 = 25_000;

/// Minimum `deslop-please` version required for `--json`, `--ignore`, multi-language, and `time-in-test`.
pub const MIN_DESLOP_PLEASE_VERSION: (u64, u64, u64) = (0, 3, 0);

const KNOWN_LINTS: &[(&str, &str)] = &[
    ("DESLOP_PLEASE_MODULE_CYCLE", "module-cycle"),
    ("DESLOP_PLEASE_TANGLE", "tangle"),
    ("DESLOP_PLEASE_FIELD_LEAK", "field-leak"),
    ("DESLOP_PLEASE_SHALLOW_MODULE", "shallow-module"),
    ("DESLOP_PLEASE_WIDE_DIRECTORY", "wide-directory"),
    ("DESLOP_PLEASE_LONG_FILE", "long-file"),
    ("DESLOP_PLEASE_TIME_IN_TEST", "time-in-test"),
];

const RUST_MANIFESTS: &[&str] = &["Cargo.toml"];
const GO_MANIFESTS: &[&str] = &["go.mod", "go.work"];
const TS_MANIFESTS: &[&str] = &["package.json", "tsconfig.json", "jsconfig.json"];
const EXTRA_LANG_MANIFESTS: &[&str] = &[
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "setup.cfg",
    "Pipfile",
    "Package.swift",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
    "CMakeLists.txt",
    "compile_commands.json",
    "meson.build",
];

/// Parses the first `MAJOR.MINOR.PATCH` semver triple from tool `--version` output.
#[must_use]
pub fn parse_semver_triple(version_text: &str) -> Option<(u64, u64, u64)> {
    for raw_token in version_text.split_whitespace() {
        let token = raw_token
            .trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';'))
            .trim_start_matches('v');
        let core = token.split(['-', '+']).next().unwrap_or(token);
        let mut parts = core.split('.');
        let (Some(maj), Some(min), Some(pat), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if let (Ok(a), Ok(b), Ok(c)) = (maj.parse::<u64>(), min.parse::<u64>(), pat.parse::<u64>())
        {
            return Some((a, b, c));
        }
    }
    None
}

/// Maps `DESLOP_PLEASE_<LINT>` entries from `disabled_rules` to valid `deslop-please --ignore` lint names.
#[must_use]
pub fn deslop_please_ignore_lints<'a>(
    disabled_rules: impl IntoIterator<Item = &'a str>,
) -> Vec<&'static str> {
    let mut ignores = BTreeSet::new();
    for raw in disabled_rules {
        let upper = raw.trim().to_ascii_uppercase();
        if !upper.starts_with("DESLOP_PLEASE_") && !upper.starts_with("DESLOP-PLEASE-") {
            continue;
        }
        let normalized = normalize_rule_id("DESLOP_PLEASE_", raw);
        if let Some((_, cli_lint)) = KNOWN_LINTS.iter().find(|(id, _)| *id == normalized) {
            ignores.insert(*cli_lint);
        }
    }
    ignores.into_iter().collect()
}

/// Builds Rust-specific `deslop-please` configuration flags (`--features`, `--all-features`, `--no-default-features`, `--target`).
#[must_use]
pub fn rust_deslop_please_cfg_args(cfg: &RepoConfig) -> Vec<String> {
    let mut out = Vec::new();
    match &cfg.rust_feature_selection {
        RustFeatureSelection::Default => {}
        RustFeatureSelection::AllFeatures => out.push("--all-features".to_string()),
        RustFeatureSelection::Selected {
            default_features,
            features,
        } => {
            if *default_features == DefaultFeaturesMode::DisableDefault {
                out.push("--no-default-features".to_string());
            }
            if !features.is_empty() {
                out.push("--features".to_string());
                out.push(features.join(","));
            }
        }
    }
    if let Some(target) = cfg.rust_target.as_deref() {
        out.push("--target".to_string());
        out.push(target.to_string());
    }
    out
}

/// Probes `deslop-please --version` for `deslop doctor`, requiring `>= 0.3.0`.
#[must_use]
pub fn probe_deslop_please(root: &Path) -> DoctorCheck {
    evaluate_deslop_please_probe(probe_tool("deslop-please", "--version", root))
}

pub(crate) fn evaluate_deslop_please_probe(version_output: Option<String>) -> DoctorCheck {
    match version_output {
        Some(ver)
            if parse_semver_triple(&ver).is_some_and(|v| v < MIN_DESLOP_PLEASE_VERSION) =>
        {
            DoctorCheck {
                name: "deslop-please".to_string(),
                level: ProbeLevel::Degraded,
                observation: format!("{ver} (requires >= 0.3.0)"),
                action: "Upgrade via `cargo install deslop-please --locked --force` (`--json`, `--ignore`, multi-language support, and `time-in-test` require v0.3.0+)."
                    .to_string(),
            }
        }
        Some(ver) => DoctorCheck {
            name: "deslop-please".to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        },
        None => DoctorCheck {
            name: "deslop-please".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install via `cargo install deslop-please --locked` for v0.3.0+ multi-language module-cycle, tangle, field-leak, shallow-module, wide-directory, long-file, and time-in-test checks."
                .to_string(),
        },
    }
}

/// Runs `deslop-please` as a D1 build-gate step for `rust`, `go`, or `typescript`,
/// honoring feature/target flags, `disabled_rules` (`--ignore`), `.deslop-please.allow`, and stale-allow notes.
#[must_use]
pub fn run_deslop_please_gate_step(
    step_name: &str,
    cli_lang: &str,
    root: &Path,
    cfg: &RepoConfig,
) -> StepResult {
    if let Some(ver) = probe_tool("deslop-please", "--version", root) {
        if parse_semver_triple(&ver).is_some_and(|v| v < MIN_DESLOP_PLEASE_VERSION) {
            return StepResult {
                name: step_name.to_string(),
                layer: Layer::BuildD1,
                status: Status::Degraded,
                duration_ms: 0,
                summary: format!(
                    "Installed `deslop-please` ({ver}) is older than v0.3.0; upgrade required."
                ),
                details: vec!["Upgrade: cargo install deslop-please --locked --force".to_string()],
                test_counts: None,
            };
        }
    } else if !run_command_bounded("deslop-please", &["--help"], root, 3_000)
        .is_ok_and(|out| out.exit_code == Some(0))
    {
        return missing_tool_step(step_name, "cargo install deslop-please --locked");
    }

    let owned = build_gate_args(cli_lang, root, cfg);
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded("deslop-please", &refs, root, timeout_ms);
    let notes: Vec<String> = outcome
        .as_ref()
        .ok()
        .filter(|o| !o.timed_out)
        .map(|o| {
            o.stdout
                .lines()
                .chain(o.stderr.lines())
                .map(str::trim)
                .filter(|l| {
                    l.starts_with("note:")
                        || l.contains("allowed entr")
                        || l.contains("fixed_allowed")
                })
                .take(8)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut step = step_from_command_output(
        step_name,
        "deslop-please",
        timeout_ms,
        outcome,
        "No module cycles, tangles, field leaks, shallow modules, wide dirs, long files, or time-in-test issues",
        "Structural architecture lints failed in deslop-please.",
    );
    if step.status == Status::Pass && !notes.is_empty() {
        step.details = notes;
    } else if !notes.is_empty() {
        for note in notes {
            if !step.details.contains(&note) {
                step.details.push(note);
            }
        }
    }
    step
}

/// Runs `deslop-please --json` when installed and converts diagnostics and stale allow entries into `DESLOP_PLEASE_*` findings.
#[must_use]
pub(crate) fn collect_deslop_please_findings(
    root: &Path,
    lang_filter: Option<Lang>,
    config: &RepoConfig,
    disabled_rules: &BTreeSet<&str>,
) -> Vec<Finding> {
    if !has_supported_manifest(root, lang_filter) || !binary_exists_on_path("deslop-please") {
        return Vec::new();
    }

    let owned = build_check_args(root, lang_filter, config, disabled_rules);
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();

    let Ok(out) = run_command_bounded("deslop-please", &refs, root, DESLOP_PLEASE_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_deslop_please_json_for_lang(root, &out.stdout, lang_filter)
}

pub(crate) fn has_supported_manifest(root: &Path, lang_filter: Option<Lang>) -> bool {
    let any_exists = |files: &[&str]| files.iter().any(|name| root.join(name).is_file());
    match lang_filter {
        Some(Lang::Rust) => any_exists(RUST_MANIFESTS),
        Some(Lang::Go) => any_exists(GO_MANIFESTS),
        Some(Lang::TypeScript) => any_exists(TS_MANIFESTS),
        Some(Lang::CrossWire | Lang::Agnostic) => false,
        None => {
            any_exists(RUST_MANIFESTS)
                || any_exists(GO_MANIFESTS)
                || any_exists(TS_MANIFESTS)
                || any_exists(EXTRA_LANG_MANIFESTS)
        }
    }
}

pub(crate) fn build_check_args(
    root: &Path,
    lang_filter: Option<Lang>,
    config: &RepoConfig,
    disabled_rules: &BTreeSet<&str>,
) -> Vec<String> {
    let mut args = vec!["--json".to_string()];
    if let Some(lang) = lang_filter {
        let cli_lang = match lang {
            Lang::Rust => Some("rust"),
            Lang::Go => Some("go"),
            Lang::TypeScript => Some("typescript"),
            Lang::CrossWire | Lang::Agnostic => None,
        };
        if let Some(flag_val) = cli_lang {
            args.push("--lang".to_string());
            args.push(flag_val.to_string());
        }
    }
    let include_rust_cfg = lang_filter == Some(Lang::Rust)
        || (lang_filter.is_none() && root.join("Cargo.toml").is_file());
    if include_rust_cfg {
        args.extend(rust_deslop_please_cfg_args(config));
    }
    for lint in deslop_please_ignore_lints(disabled_rules.iter().copied()) {
        args.push("--ignore".to_string());
        args.push(lint.to_string());
    }
    if root.join(".deslop-please.allow").is_file() {
        args.push("--allow".to_string());
        args.push(".deslop-please.allow".to_string());
    }
    args
}

pub(crate) fn build_gate_args(cli_lang: &str, root: &Path, cfg: &RepoConfig) -> Vec<String> {
    let mut args = vec!["--lang".to_string(), cli_lang.to_string()];
    if cli_lang == "rust" {
        args.extend(rust_deslop_please_cfg_args(cfg));
    }
    for lint in deslop_please_ignore_lints(cfg.disabled_rules.iter().map(String::as_str)) {
        args.push("--ignore".to_string());
        args.push(lint.to_string());
    }
    if root.join(".deslop-please.allow").is_file() {
        args.push("--allow".to_string());
        args.push(".deslop-please.allow".to_string());
    }
    args
}

/// Parses `deslop-please --json` stdout into normalized `DESLOP_PLEASE_*` `Finding` entries.
#[must_use]
pub fn parse_deslop_please_json(root: &Path, stdout: &str) -> Vec<Finding> {
    parse_deslop_please_json_for_lang(root, stdout, None)
}

fn parse_deslop_please_json_for_lang(
    root: &Path,
    stdout: &str,
    lang_filter: Option<Lang>,
) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let mut findings: Vec<Finding> = extract_items_array(&val, &["diagnostics", "findings"])
        .map(|items| {
            items
                .iter()
                .filter_map(|item| parse_diagnostic(root, item))
                .collect()
        })
        .unwrap_or_default();

    if let Some(obj) = val.as_object()
        && let Some(fixed) = first_usize(obj, &["fixed_allowed"])
        && fixed > 0
    {
        let raw_allow = first_str(obj, &["allow_path"]).unwrap_or(".deslop-please.allow");
        let allow_file = normalize_path(root, raw_allow);
        let noun = if fixed == 1 { "entry" } else { "entries" };
        let verb = if fixed == 1 { "is" } else { "are" };
        let lang = lang_filter.unwrap_or_else(|| infer_workspace_lang(root));
        findings.push(Finding {
            rule_id: "DESLOP_PLEASE_FIXED_ALLOWED".to_string(),
            lang,
            layer: Layer::BuildD1,
            severity: Severity::Warning,
            file: allow_file.clone(),
            line: 1,
            what: format!("{fixed} allowed {noun} in {allow_file} {verb} now fixed."),
            why: "Stale allowlist entries in .deslop-please.allow let resolved structural debt silently regress."
                .to_string(),
            fix: format!(
                "Run `deslop-please --update-allow {allow_file}` to prune resolved entries and tighten the allowlist."
            ),
            snippet: format!("fixed_allowed={fixed}"),
        });
    }

    findings
}

fn infer_workspace_lang(root: &Path) -> Lang {
    if root.join("Cargo.toml").is_file() {
        Lang::Rust
    } else if root.join("go.mod").is_file() || root.join("go.work").is_file() {
        Lang::Go
    } else if root.join("package.json").is_file() || root.join("tsconfig.json").is_file() {
        Lang::TypeScript
    } else {
        Lang::Agnostic
    }
}

fn parse_diagnostic(root: &Path, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    let raw_lint = first_str(obj, &["lint", "rule", "code"]).unwrap_or("FINDING");
    let rule_id = normalize_rule_id("DESLOP_PLEASE_", raw_lint);
    let raw_file = first_str(obj, &["file", "path"]).unwrap_or(".");
    let file = normalize_path(root, raw_file);
    let line = first_usize(obj, &["line", "start_line"])
        .unwrap_or(1)
        .max(1);
    let message = first_str(obj, &["message", "what"])
        .unwrap_or("Structural architecture issue reported by deslop-please.")
        .to_string();
    let key = first_str(obj, &["key"]).map(str::trim).unwrap_or("");
    let notes_joined = obj
        .get("notes")
        .and_then(Value::as_array)
        .map(|notes| {
            notes
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(3)
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default();

    let snippet = if !key.is_empty() && !message.contains(key) && !notes_joined.contains(key) {
        if notes_joined.is_empty() {
            format!("key={key}")
        } else {
            format!("key={key}; {notes_joined}")
        }
    } else {
        notes_joined
    };

    let (why, fix) = lint_guidance(raw_lint);
    let lang = infer_lang_from_path(&file);

    Some(Finding {
        rule_id,
        lang,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file,
        line,
        what: message,
        why: why.to_string(),
        fix: fix.to_string(),
        snippet,
    })
}

fn lint_guidance(lint: &str) -> (&'static str, &'static str) {
    match lint.trim().to_ascii_lowercase().as_str() {
        "module-cycle" => (
            "Cyclic module imports couple layers together and make isolated changes fragile.",
            "Break the cycle by extracting shared types or helpers into a lower leaf module.",
        ),
        "tangle" => (
            "Densely coupled modules with bidirectional dependencies act as one hidden monolith.",
            "Untangle the cluster into a clean one-way DAG with a narrow facade or shared leaf contract module.",
        ),
        "field-leak" => (
            "Exposing internal struct fields across modules leaks representation details and breaks invariants.",
            "Make leaked fields private and expose behavior through narrow methods on the owning module.",
        ),
        "shallow-module" => (
            "A shallow module exposes too many tiny entry points relative to its hidden logic.",
            "Merge thin pass-through wrappers into callers or deepen the module behind a simpler cohesive API.",
        ),
        "wide-directory" => (
            "Too many sibling files in one flat directory dilute module boundaries.",
            "Group related files into focused submodules with narrow re-exports.",
        ),
        "long-file" => (
            "Oversized source files mix unrelated responsibilities and slow down code reviews.",
            "Split unrelated responsibilities into cohesive submodules.",
        ),
        "time-in-test" => (
            "Sleeping or reading wall-clock time in tests creates slow, flaky, timing-dependent failures.",
            "Wait on an explicit condition or channel, or inject a deterministic mock clock.",
        ),
        _ => (
            "Detected by deslop-please structural architecture analysis (deep modules, narrow interfaces).",
            "Refactor the module boundary or record accepted debt via `deslop-please --update-allow .deslop-please.allow`.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_semver_and_evaluates_doctor_probe_versions() {
        assert_eq!(parse_semver_triple("deslop-please 0.3.0"), Some((0, 3, 0)));
        assert_eq!(
            parse_semver_triple("deslop-please v0.2.9-rc.1"),
            Some((0, 2, 9))
        );
        assert_eq!(parse_semver_triple("deslopfy 0.5.0"), Some((0, 5, 0)));
        assert_eq!(parse_semver_triple("no-version-here"), None);

        let old = evaluate_deslop_please_probe(Some("deslop-please 0.2.4".to_string()));
        assert_eq!(old.level, ProbeLevel::Degraded);
        assert!(
            old.action
                .contains("cargo install deslop-please --locked --force")
        );

        let cur = evaluate_deslop_please_probe(Some("deslop-please 0.3.0".to_string()));
        assert_eq!(cur.level, ProbeLevel::Healthy);
        assert!(cur.action.is_empty());

        let missing = evaluate_deslop_please_probe(None);
        assert_eq!(missing.level, ProbeLevel::Degraded);
        assert!(
            missing
                .action
                .contains("cargo install deslop-please --locked")
        );
    }

    #[test]
    fn maps_disabled_rules_and_builds_check_and_gate_args() {
        let ignores = deslop_please_ignore_lints([
            "DESLOP_PLEASE_WIDE_DIRECTORY",
            "deslop_please_time_in_test",
            "DESLOP_PLEASE_FIXED_ALLOWED",
            "DESLOP_PLEASE_NOT_A_LINT",
            "RUST_PROD_UNWRAP",
        ]);
        assert_eq!(ignores, vec!["time-in-test", "wide-directory"]);

        let cfg = RepoConfig {
            rust_feature_selection: RustFeatureSelection::Selected {
                default_features: DefaultFeaturesMode::DisableDefault,
                features: vec!["mcp".to_string(), "testing".to_string()],
            },
            rust_target: Some("x86_64-unknown-linux-gnu".to_string()),
            disabled_rules: vec!["DESLOP_PLEASE_SHALLOW_MODULE".to_string()],
            ..RepoConfig::default()
        };
        let disabled: BTreeSet<&str> = cfg.disabled_rules.iter().map(String::as_str).collect();
        let check_args =
            build_check_args(Path::new("/nonexistent"), Some(Lang::Rust), &cfg, &disabled);
        assert_eq!(
            check_args,
            vec![
                "--json",
                "--lang",
                "rust",
                "--no-default-features",
                "--features",
                "mcp,testing",
                "--target",
                "x86_64-unknown-linux-gnu",
                "--ignore",
                "shallow-module",
            ]
        );
        let go_args = build_gate_args("go", Path::new("/nonexistent"), &cfg);
        assert_eq!(go_args, vec!["--lang", "go", "--ignore", "shallow-module"]);
    }

    #[test]
    fn parses_v03_json_diagnostics_keys_notes_and_fixed_allowed() {
        let json = r#"banner line
        {
            "ok": false,
            "count": 2,
            "fixed_allowed": 2,
            "allow_path": ".deslop-please.allow",
            "diagnostics": [
                {
                    "lint": "module-cycle",
                    "key": "core::a,core::b",
                    "message": "2 modules in `core` use each other in a circle",
                    "notes": ["members: a, b", "edge: a -> b"],
                    "file": "crates/core/src/a.rs",
                    "line": 12
                },
                {
                    "lint": "time-in-test",
                    "key": "web::timing",
                    "message": "`web::timing` uses the real clock",
                    "notes": ["web/src/app.test.ts:44:1: `Date.now`"],
                    "file": "web/src/app.test.ts",
                    "line": 44
                }
            ]
        }"#;
        let parsed = parse_deslop_please_json(Path::new("/repo"), json);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].rule_id, "DESLOP_PLEASE_MODULE_CYCLE");
        assert_eq!(parsed[0].lang, Lang::Rust);
        assert!(parsed[0].snippet.contains("key=core::a,core::b"));
        assert!(parsed[0].snippet.contains("members: a, b"));
        assert_eq!(parsed[1].rule_id, "DESLOP_PLEASE_TIME_IN_TEST");
        assert_eq!(parsed[1].lang, Lang::TypeScript);
        assert_eq!(parsed[2].rule_id, "DESLOP_PLEASE_FIXED_ALLOWED");
        assert_eq!(parsed[2].file, ".deslop-please.allow");
        assert!(parsed[2].what.contains("2 allowed entries"));
        assert!(
            parsed[2]
                .fix
                .contains("--update-allow .deslop-please.allow")
        );
    }
}
