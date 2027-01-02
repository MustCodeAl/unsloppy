//! Optional external `deslop-please` (v0.3.0+, v0.4.0+ recommended) companion integration across `unsloppy check`, `unsloppy gate`, and `unsloppy doctor`.
//!
//! Translates `unsloppy.toml` settings (`disabled_rules`, Rust feature selection, `rust_target`) and
//! `.deslop-please.allow` into `deslop-please` CLI flags across all 8 supported languages.

use std::collections::BTreeSet;
use std::path::Path;

use unsloppy_schema::types::{Finding, Lang, Layer, RepoConfig, Status, StepResult};
use unsloppy_sys::{binary_exists_on_path, probe_tool, run_command_bounded};

use crate::companion_util::{
    CliCapabilities, normalize_rule_id, probe_cli_capabilities, run_nonempty_stdout,
};
use crate::companions::deslop_please_guidance::{
    is_synthetic_meta_rule, parse_deslop_please_json_for_lang,
};
use crate::pack::{DoctorCheck, ProbeLevel, missing_tool_step};
use crate::step_exec::{gate_step_timeout_ms, step_from_command_output};

const DESLOP_PLEASE_TIMEOUT_MS: u64 = 25_000;

/// Minimum `deslop-please` version required for `--json`, `--ignore`, multi-language, and `time-in-test`.
pub const MIN_DESLOP_PLEASE_VERSION: (u64, u64, u64) = (0, 3, 0);

/// Recommended `deslop-please` version adding `repeated-work` and `repeated-logic` checks.
pub const RECOMMENDED_DESLOP_PLEASE_VERSION: (u64, u64, u64) = (0, 4, 0);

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

/// Parses the first `MAJOR.MINOR.PATCH` semver triple from tool `--version` output via `semver`.
#[must_use]
pub fn parse_semver_triple(version_text: &str) -> Option<(u64, u64, u64)> {
    for raw_token in version_text.split_whitespace() {
        let token = raw_token
            .trim_matches(|c: char| matches!(c, '(' | ')' | ',' | ';'))
            .trim_start_matches('v');
        if let Ok(ver) = semver::Version::parse(token) {
            return Some((ver.major, ver.minor, ver.patch));
        }
    }
    None
}

/// Maps any syntactically valid `DESLOP_PLEASE_<LINT>` or `DESLOP-PLEASE-<LINT>` entry
/// in `disabled_rules` to a kebab-case `deslop-please --ignore` lint name.
///
/// Synthetic `unsloppy` meta-rules (`DESLOP_PLEASE_FIXED_ALLOWED`) and malformed suffixes
/// containing non-identifier characters are ignored.
#[must_use]
pub fn deslop_please_ignore_lints<'a>(
    disabled_rules: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let mut ignores = BTreeSet::new();
    for raw in disabled_rules {
        if let Some(cli_lint) = parse_deslop_please_ignore_lint(raw) {
            ignores.insert(cli_lint);
        }
    }
    ignores.into_iter().collect()
}

fn parse_deslop_please_ignore_lint(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let upper = trimmed.to_ascii_uppercase();
    let suffix = if upper.starts_with("DESLOP_PLEASE_") {
        trimmed.get("DESLOP_PLEASE_".len()..)?
    } else if upper.starts_with("DESLOP-PLEASE-") {
        trimmed.get("DESLOP-PLEASE-".len()..)?
    } else {
        return None;
    };
    if !suffix
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic())
        || !suffix
            .bytes()
            .all(|b| unsloppy_sys::is_ascii_ident_byte(b) || b == b'-')
    {
        return None;
    }
    if is_synthetic_meta_rule(&normalize_rule_id("DESLOP_PLEASE_", trimmed)) {
        return None;
    }
    let mut kebab = String::with_capacity(suffix.len());
    let mut prev_dash = false;
    for b in suffix.bytes() {
        if b == b'_' || b == b'-' {
            if !kebab.is_empty() && !prev_dash {
                kebab.push('-');
                prev_dash = true;
            }
        } else {
            kebab.push(char::from(b.to_ascii_lowercase()));
            prev_dash = false;
        }
    }
    let clean = kebab.trim_end_matches('-');
    if clean.is_empty()
        || !clean
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic())
    {
        return None;
    }
    Some(clean.to_string())
}

/// Builds Rust-specific `deslop-please` configuration flags (`--features`, `--all-features`, `--no-default-features`, `--target`).
#[must_use]
pub fn rust_deslop_please_cfg_args(cfg: &RepoConfig) -> Vec<String> {
    let mut out = crate::pack::rust_feature_cli_args(&cfg.rust_feature_selection);
    if let Some(target) = cfg.rust_target.as_deref() {
        out.push("--target".to_string());
        out.push(target.to_string());
    }
    out
}

/// Probes `deslop-please --version` for `unsloppy doctor`, requiring `>= 0.3.0` (`>= 0.4.0` recommended).
#[must_use]
pub fn probe_deslop_please(root: &Path) -> DoctorCheck {
    evaluate_deslop_please_probe(probe_tool("deslop-please", "--version", root))
}

pub(crate) fn evaluate_deslop_please_probe(version_output: Option<String>) -> DoctorCheck {
    match version_output {
        Some(ver) if parse_semver_triple(&ver).is_some_and(|v| v < MIN_DESLOP_PLEASE_VERSION) => {
            DoctorCheck {
                name: "deslop-please".to_string(),
                level: ProbeLevel::Degraded,
                observation: format!("{ver} (requires >= 0.3.0)"),
                action: "Upgrade via `cargo install deslop-please --locked --force` (`--json`, `--ignore`, multi-language support, and `time-in-test` require v0.3.0+; v0.4.0+ adds `repeated-work` and `repeated-logic`)."
                    .to_string(),
            }
        }
        Some(ver)
            if parse_semver_triple(&ver)
                .is_some_and(|v| v < RECOMMENDED_DESLOP_PLEASE_VERSION) =>
        {
            DoctorCheck {
                name: "deslop-please".to_string(),
                level: ProbeLevel::Healthy,
                observation: format!("{ver} (v0.4.0+ adds repeated-work and repeated-logic)"),
                action: String::new(),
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
            action: "Install via `cargo install deslop-please --locked` for multi-language module-cycle, tangle, field-leak, shallow-module, wide-directory, long-file, time-in-test, repeated-work, and repeated-logic checks (v0.4.0+ recommended, >= 0.3.0 supported)."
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
    let caps = probe_cli_capabilities("deslop-please", &["--help"], Some("--version"), root);
    if let Some(ver) = caps.version() {
        if parse_semver_triple(ver).is_some_and(|v| v < MIN_DESLOP_PLEASE_VERSION) {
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
    } else if !caps.help_available() {
        return missing_tool_step(step_name, "cargo install deslop-please --locked");
    }

    let owned = build_gate_args_with_caps(cli_lang, root, cfg, &caps);
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded("deslop-please", &refs, root, timeout_ms);
    let notes: Vec<String> = outcome
        .as_ref()
        .ok()
        .filter(|o| !o.timed_out)
        .map_or_default(|o| {
            o.trimmed_output_lines()
                .filter(|l| {
                    l.starts_with("note:")
                        || l.contains("allowed entr")
                        || l.contains("fixed_allowed")
                })
                .take(8)
                .map(ToString::to_string)
                .collect()
        });

    let mut step = step_from_command_output(
        step_name,
        "deslop-please",
        timeout_ms,
        outcome,
        "No module cycles, tangles, field leaks, shallow modules, wide dirs, long files, time-in-test, repeated-work, or repeated-logic issues",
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

    let caps = probe_cli_capabilities("deslop-please", &["--help"], Some("--version"), root);
    if caps.advertised_flag("--json") == Some(false) {
        return Vec::new();
    }
    let owned = build_check_args_with_caps(root, lang_filter, config, disabled_rules, &caps);
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();

    let Some(stdout) = run_nonempty_stdout("deslop-please", &refs, root, DESLOP_PLEASE_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    parse_deslop_please_json_for_lang(root, &stdout, lang_filter)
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

#[cfg(test)]
pub(crate) fn build_check_args(
    root: &Path,
    lang_filter: Option<Lang>,
    config: &RepoConfig,
    disabled_rules: &BTreeSet<&str>,
) -> Vec<String> {
    build_check_args_with_caps(
        root,
        lang_filter,
        config,
        disabled_rules,
        &CliCapabilities::unknown(),
    )
}

pub(crate) fn build_check_args_with_caps(
    root: &Path,
    lang_filter: Option<Lang>,
    config: &RepoConfig,
    disabled_rules: &BTreeSet<&str>,
    caps: &CliCapabilities,
) -> Vec<String> {
    let mut args = vec!["--json".to_string()];
    if let Some(lang) = lang_filter
        && caps.supports_flag("--lang")
    {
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
        append_supported_rust_cfg_args(&mut args, config, caps);
    }
    append_supported_ignore_args(&mut args, disabled_rules.iter().copied(), caps);
    append_allow_file_arg(&mut args, root, caps);
    args
}

#[cfg(test)]
pub(crate) fn build_gate_args(cli_lang: &str, root: &Path, cfg: &RepoConfig) -> Vec<String> {
    build_gate_args_with_caps(cli_lang, root, cfg, &CliCapabilities::unknown())
}

pub(crate) fn build_gate_args_with_caps(
    cli_lang: &str,
    root: &Path,
    cfg: &RepoConfig,
    caps: &CliCapabilities,
) -> Vec<String> {
    let mut args = Vec::new();
    if caps.supports_flag("--lang") {
        args.push("--lang".to_string());
        args.push(cli_lang.to_string());
    }
    if cli_lang == "rust" {
        append_supported_rust_cfg_args(&mut args, cfg, caps);
    }
    append_supported_ignore_args(
        &mut args,
        cfg.disabled_rules.iter().map(String::as_str),
        caps,
    );
    append_allow_file_arg(&mut args, root, caps);
    args
}

fn append_allow_file_arg(args: &mut Vec<String>, root: &Path, caps: &CliCapabilities) {
    if root.join(".deslop-please.allow").is_file() && caps.supports_flag("--allow") {
        args.push("--allow".to_string());
        args.push(".deslop-please.allow".to_string());
    }
}

fn append_supported_rust_cfg_args(
    args: &mut Vec<String>,
    cfg: &RepoConfig,
    caps: &CliCapabilities,
) {
    let raw = rust_deslop_please_cfg_args(cfg);
    let mut iter = raw.into_iter();
    while let Some(flag) = iter.next() {
        let takes_value = flag == "--features" || flag == "--target";
        let value = if takes_value { iter.next() } else { None };
        if caps.supports_flag(&flag) {
            args.push(flag);
            if let Some(val) = value {
                args.push(val);
            }
        }
    }
}

fn append_supported_ignore_args<'a>(
    args: &mut Vec<String>,
    disabled_rules: impl IntoIterator<Item = &'a str>,
    caps: &CliCapabilities,
) {
    if !caps.supports_flag("--ignore") {
        return;
    }
    let filter_by_help_lints = caps.help_available() && caps.mentions_token("module-cycle");
    for lint in deslop_please_ignore_lints(disabled_rules) {
        if !filter_by_help_lints || caps.mentions_token(&lint) {
            args.push("--ignore".to_string());
            args.push(lint);
        }
    }
}

/// Parses `deslop-please --json` (or SARIF 2.1.0) stdout into normalized `DESLOP_PLEASE_*` `Finding` entries.
#[must_use]
pub fn parse_deslop_please_json(root: &Path, stdout: &str) -> Vec<Finding> {
    parse_deslop_please_json_for_lang(root, stdout, None)
}

#[cfg(test)]
mod tests {
    use unsloppy_schema::types::Severity;

    use super::*;

    #[test]
    fn parses_semver_and_evaluates_doctor_probe_versions() {
        assert_eq!(parse_semver_triple("deslop-please 0.3.0"), Some((0, 3, 0)));
        assert_eq!(parse_semver_triple("deslop-please 0.4.0"), Some((0, 4, 0)));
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
        assert!(old.action.contains("repeated-work"));

        let legacy = evaluate_deslop_please_probe(Some("deslop-please 0.3.0".to_string()));
        assert_eq!(legacy.level, ProbeLevel::Healthy);
        assert!(legacy.action.is_empty());
        assert!(legacy.observation.contains("0.4.0+"));
        assert!(legacy.observation.contains("repeated-logic"));

        let current = evaluate_deslop_please_probe(Some("deslop-please 0.4.0".to_string()));
        assert_eq!(current.level, ProbeLevel::Healthy);
        assert_eq!(current.observation, "deslop-please 0.4.0");
        assert!(current.action.is_empty());

        let missing = evaluate_deslop_please_probe(None);
        assert_eq!(missing.level, ProbeLevel::Degraded);
        assert!(
            missing
                .action
                .contains("cargo install deslop-please --locked")
        );
        assert!(missing.action.contains("repeated-work"));
        assert!(missing.action.contains("repeated-logic"));
    }

    #[test]
    fn maps_disabled_rules_and_builds_check_and_gate_args() {
        use unsloppy_schema::types::{DefaultFeaturesMode, RustFeatureSelection};
        let ignores = deslop_please_ignore_lints([
            "DESLOP_PLEASE_WIDE_DIRECTORY",
            "deslop_please_time_in_test",
            "DESLOP_PLEASE_REPEATED_WORK",
            "deslop_please_repeated_logic",
            "DESLOP_PLEASE_FUTURE_CHECK",
            "deslop-please-new-v5-rule",
            "DESLOP_PLEASE_FIXED_ALLOWED",
            "DESLOP_PLEASE_BAD;FLAG",
            "DESLOP_PLEASE_--EVIL",
            "RUST_PROD_UNWRAP",
        ]);
        assert_eq!(
            ignores,
            vec![
                "future-check",
                "new-v5-rule",
                "repeated-logic",
                "repeated-work",
                "time-in-test",
                "wide-directory",
            ]
        );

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

    #[test]
    fn parses_v04_repeated_work_and_repeated_logic_diagnostics() {
        let json = r#"{
            "ok": false,
            "count": 2,
            "fixed_allowed": 0,
            "diagnostics": [
                {
                    "lint": "repeated-work",
                    "key": "demo::sum_twice -> demo::helper",
                    "message": "`demo::sum_twice` has `demo::helper` done twice on `xs`",
                    "notes": ["src/lib.rs:19:1: `helper`", "src/lib.rs:20:1: `helper`"],
                    "file": "src/lib.rs",
                    "line": 20
                },
                {
                    "lint": "repeated-logic",
                    "key": "a = 0; for (b) in c { a += b }; return a",
                    "message": "`a.process_alpha` and 1 function more are all `total = 0; ...`",
                    "notes": ["src/calc.py:13:1: `a.process_alpha`", "src/calc.py:26:1: `a.process_beta`"],
                    "file": "src/calc.py",
                    "line": 26
                }
            ]
        }"#;
        let parsed = parse_deslop_please_json(Path::new("/repo"), json);
        assert_eq!(parsed.len(), 2);

        let repeated_work = &parsed[0];
        assert_eq!(repeated_work.rule_id, "DESLOP_PLEASE_REPEATED_WORK");
        assert_eq!(repeated_work.lang, Lang::Rust);
        assert_eq!(repeated_work.layer, Layer::BuildD1);
        assert_eq!(repeated_work.severity, Severity::Warning);
        assert_eq!(repeated_work.file, "src/lib.rs");
        assert_eq!(repeated_work.line, 20);
        assert!(
            repeated_work
                .snippet
                .contains("demo::sum_twice -> demo::helper")
        );
        assert!(!repeated_work.why.contains("Detected by deslop-please"));
        assert!(repeated_work.fix.contains("local binding"));

        let repeated_logic = &parsed[1];
        assert_eq!(repeated_logic.rule_id, "DESLOP_PLEASE_REPEATED_LOGIC");
        assert_eq!(repeated_logic.lang, Lang::Agnostic);
        assert_eq!(repeated_logic.layer, Layer::BuildD1);
        assert_eq!(repeated_logic.severity, Severity::Warning);
        assert_eq!(repeated_logic.file, "src/calc.py");
        assert_eq!(repeated_logic.line, 26);
        assert!(repeated_logic.snippet.contains("a.process_alpha"));
        assert!(!repeated_logic.why.contains("Detected by deslop-please"));
        assert!(repeated_logic.fix.contains("cohesive helper"));
    }

    #[test]
    fn capability_gating_forwards_advertised_future_lints_and_skips_unsupported() {
        let cfg = RepoConfig {
            disabled_rules: vec![
                "DESLOP_PLEASE_WIDE_DIRECTORY".to_string(),
                "DESLOP_PLEASE_REPEATED_WORK".to_string(),
                "DESLOP_PLEASE_FUTURE_LINT".to_string(),
            ],
            ..RepoConfig::default()
        };
        let disabled: BTreeSet<&str> = cfg.disabled_rules.iter().map(String::as_str).collect();

        let v03_caps = CliCapabilities::from_help_text(
            Some("deslop-please 0.3.0".to_string()),
            "Runs the lints (module-cycle, wide-directory) [--json] [--lang <l>] [--ignore <lint>]",
        );
        let v03_args = build_check_args_with_caps(
            Path::new("/nonexistent"),
            Some(Lang::Rust),
            &cfg,
            &disabled,
            &v03_caps,
        );
        assert_eq!(
            v03_args,
            vec!["--json", "--lang", "rust", "--ignore", "wide-directory"]
        );

        let v05_caps = CliCapabilities::from_help_text(
            Some("deslop-please 0.5.0".to_string()),
            "Runs the lints (module-cycle, wide-directory, repeated-work, future-lint) [--json] [--lang <l>] [--ignore <lint>]",
        );
        let v05_args = build_check_args_with_caps(
            Path::new("/nonexistent"),
            Some(Lang::Rust),
            &cfg,
            &disabled,
            &v05_caps,
        );
        assert_eq!(
            v05_args,
            vec![
                "--json",
                "--lang",
                "rust",
                "--ignore",
                "future-lint",
                "--ignore",
                "repeated-work",
                "--ignore",
                "wide-directory",
            ]
        );
    }

    #[test]
    fn parses_future_lint_metadata_and_sarif_output_leniently() {
        let future_json = r#"{
            "ok": false,
            "count": 1,
            "schema_version": 2,
            "future_summary": {"new_metric": 7},
            "diagnostics": [
                {
                    "lint": "future-lint",
                    "key": "core::future",
                    "severity": "error",
                    "message": "Future structural smell detected",
                    "why": "Companion rationale explains future invariant.",
                    "help": "Apply companion-recommended split.",
                    "url": "https://example.invalid/future-lint",
                    "notes": ["crates/core/src/a.rs:10:1: extra context"],
                    "file": "crates/core/src/a.rs",
                    "line": 10,
                    "confidence": 0.99
                }
            ]
        }"#;
        let parsed = parse_deslop_please_json(Path::new("/repo"), future_json);
        assert_eq!(parsed.len(), 1);
        let item = &parsed[0];
        assert_eq!(item.rule_id, "DESLOP_PLEASE_FUTURE_LINT");
        assert_eq!(item.severity, Severity::Error);
        assert_eq!(item.why, "Companion rationale explains future invariant.");
        assert!(item.fix.contains("Apply companion-recommended split."));
        assert!(item.fix.contains("https://example.invalid/future-lint"));

        let sarif = r#"{
            "version": "2.1.0",
            "runs": [{
                "tool": {"driver": {"name": "deslop-please", "rules": [{
                    "id": "future-sarif-lint",
                    "shortDescription": {"text": "SARIF rule reason."},
                    "help": {"text": "SARIF rule fix."}
                }]}},
                "results": [{
                    "ruleId": "future-sarif-lint",
                    "level": "warning",
                    "message": {"text": "SARIF finding message"},
                    "locations": [{"physicalLocation": {
                        "artifactLocation": {"uri": "src/mod.rs"},
                        "region": {"startLine": 15}
                    }}]
                }]
            }]
        }"#;
        let sarif_parsed = parse_deslop_please_json(Path::new("/repo"), sarif);
        assert_eq!(sarif_parsed.len(), 1);
        assert_eq!(sarif_parsed[0].rule_id, "DESLOP_PLEASE_FUTURE_SARIF_LINT");
        assert_eq!(sarif_parsed[0].why, "SARIF rule reason.");
        assert_eq!(sarif_parsed[0].fix, "SARIF rule fix.");
        assert_eq!(sarif_parsed[0].line, 15);
        assert_eq!(
            crate::companions::deslop_please_guidance::KNOWN_LINTS.len(),
            9
        );
    }
}
