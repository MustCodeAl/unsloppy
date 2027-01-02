//! Layered configuration loader for `unsloppy` (defaults < global < `mise` < project < local < env).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

pub use crate::config_error::ConfigError;
use crate::config_validate::{
    RawRuleException, build_feature_selection, parse_lang_limits, parse_languages,
    parse_rule_exceptions, parse_rust_deep_checks, validate_min_coverage_lines,
    validate_positive_limit, validate_rust_target,
};
use crate::custom_rule::{RawCustomRule, parse_custom_rules};
use crate::types::{CodeAssumptions, DefaultFeaturesMode, RepoConfig, RustFeatureSelection};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawRepoConfig {
    languages: Option<Vec<String>>,
    max_prod_file_lines: Option<usize>,
    max_prod_file_lines_by_lang: BTreeMap<String, usize>,
    max_fn_lines: Option<usize>,
    max_fn_lines_by_lang: BTreeMap<String, usize>,
    max_dir_files: Option<usize>,
    layer_order: Option<Vec<String>>,
    crate_order: Option<Vec<String>>,
    ts_layer_order: Option<Vec<String>>,
    ts_tla_specs: Option<Vec<String>>,
    exclude_dirs: Option<Vec<String>>,
    disabled_rules: Option<Vec<String>>,
    exceptions: Vec<RawRuleException>,
    wire_dto_types: Option<Vec<String>>,
    wire_client_dirs: Option<Vec<String>>,
    rust_features: Option<Vec<String>>,
    rust_all_features: Option<bool>,
    rust_no_default_features: Option<bool>,
    rust_target: Option<String>,
    rust_deep_checks: Option<Vec<String>>,
    rust_min_coverage_lines: Option<u8>,
    custom_rules: Vec<RawCustomRule>,
    auditmysite: Option<crate::types::AuditmysiteConfig>,
}

/// Primary configuration filename (`unsloppy.toml`).
pub const CONFIG_FILE_PRIMARY: &str = "unsloppy.toml";
/// Primary hidden state directory (`.unsloppy`).
pub const STATE_DIR_PRIMARY: &str = ".unsloppy";

/// Resolves the existing project config path (`unsloppy.toml`, `.unsloppy/config.toml`, `.unsloppy.toml`).
#[must_use]
pub fn resolve_config_path(root: &Path) -> Option<PathBuf> {
    for rel in [
        CONFIG_FILE_PRIMARY,
        ".unsloppy/config.toml",
        ".unsloppy.toml",
    ] {
        let candidate = root.join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Resolves a state file under `.unsloppy/<rel_name>`.
#[must_use]
pub fn resolve_state_file(root: &Path, rel_name: &str) -> Option<(String, PathBuf)> {
    let primary_rel = format!("{STATE_DIR_PRIMARY}/{rel_name}");
    let primary = root.join(&primary_rel);
    if primary.is_file() {
        return Some((primary_rel, primary));
    }
    None
}

/// Reads an `UNSLOPPY_<SUFFIX>` environment variable.
#[must_use]
pub fn env_var(suffix: &str) -> Option<String> {
    std::env::var(format!("UNSLOPPY_{suffix}")).ok()
}

/// Returns `true` when `UNSLOPPY_<SUFFIX>` is set in the environment.
#[must_use]
pub fn env_flag(suffix: &str) -> bool {
    std::env::var_os(format!("UNSLOPPY_{suffix}")).is_some()
}

/// Adds escape-hatch and capability counts from `next` into `dst`.
pub fn merge_code_assumptions(dst: &mut CodeAssumptions, next: CodeAssumptions) {
    dst.allow_attributes = dst.allow_attributes.saturating_add(next.allow_attributes);
    dst.unsafe_blocks = dst.unsafe_blocks.saturating_add(next.unsafe_blocks);
    dst.ffi_externs = dst.ffi_externs.saturating_add(next.ffi_externs);
    dst.inline_asm = dst.inline_asm.saturating_add(next.inline_asm);
    for (cap, count) in next.capabilities {
        if count > 0 {
            let entry = dst.capabilities.entry(cap).or_insert(0);
            *entry = entry.saturating_add(count);
        }
    }
}

/// Converts a [`RustFeatureSelection`] into Cargo / `deslop-please` CLI flags.
#[must_use]
pub fn rust_feature_cli_args(selection: &RustFeatureSelection) -> Vec<String> {
    let mut out = Vec::new();
    match selection {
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
    out
}

/// Loads layered configuration for `root` across global config, `mise` files, project files,
/// local overrides, and `UNSLOPPY_*` environment variables.
///
/// # Errors
/// Returns [`ConfigError`] if any discovered config file has invalid syntax or unknown keys.
pub fn load_repo_config(root: &Path) -> Result<RepoConfig, ConfigError> {
    load_repo_config_with_sources(root).map(|(cfg, _)| cfg)
}

/// Loads layered configuration for `root` and returns the ordered list of active config sources
/// (from lowest to highest precedence).
///
/// Precedence order:
/// 1. Built-in defaults
/// 2. User global config (`$XDG_CONFIG_HOME/unsloppy/config.toml` or `~/.config/unsloppy/config.toml`)
/// 3. Project `mise` files (`mise.toml`, `.mise.toml`, `mise.local.toml`: `[settings.unsloppy]` & `[env]` `UNSLOPPY_*`)
/// 4. Project config (`$UNSLOPPY_CONFIG`, `unsloppy.toml`, `.unsloppy/config.toml`, or `.unsloppy.toml`)
/// 5. Project local override (`unsloppy.local.toml`, `.unsloppy/config.local.toml`)
/// 6. Process environment variables (`UNSLOPPY_*`)
///
/// # Errors
/// Returns [`ConfigError`] if any discovered config file has invalid syntax or invalid values.
pub fn load_repo_config_with_sources(
    root: &Path,
) -> Result<(RepoConfig, Vec<String>), ConfigError> {
    let mut cfg = RepoConfig::default();
    let mut sources = Vec::new();
    let mut has_explicit_feature_flags = (false, false, Vec::<String>::new());

    // 1. User global config
    if let Some(global_path) = resolve_global_config_path() {
        let raw = read_config_file(&global_path)?;
        let parsed = parse_raw_repo_config(&raw, &global_path.display().to_string())?;
        apply_raw_config(&mut cfg, &mut has_explicit_feature_flags, parsed)?;
        sources.push(format!("global: {}", global_path.display()));
    }

    // 2. Project mise files (`[settings.unsloppy]` / `[unsloppy]` / `[env]` UNSLOPPY_*)
    for mise_rel in ["mise.toml", ".mise.toml", "mise.local.toml"] {
        let path = root.join(mise_rel);
        if path.is_file() {
            let raw = read_config_file(&path)?;
            if apply_mise_config(&mut cfg, &mut has_explicit_feature_flags, &raw, mise_rel)? {
                sources.push(format!("mise: {mise_rel}"));
            }
        }
    }

    // 3. Explicit `$UNSLOPPY_CONFIG` or project config
    let project_cfg = env_var("CONFIG")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .or_else(|| resolve_config_path(root));
    if let Some(path) = project_cfg {
        let raw = read_config_file(&path)?;
        let parsed = parse_raw_repo_config(&raw, &path.display().to_string())?;
        apply_raw_config(&mut cfg, &mut has_explicit_feature_flags, parsed)?;
        sources.push(format!("project: {}", path.display()));
    }

    // 4. Project local override (uncommitted dev overrides)
    for local_rel in ["unsloppy.local.toml", ".unsloppy/config.local.toml"] {
        let path = root.join(local_rel);
        if path.is_file() {
            let raw = read_config_file(&path)?;
            let parsed = parse_raw_repo_config(&raw, &path.display().to_string())?;
            apply_raw_config(&mut cfg, &mut has_explicit_feature_flags, parsed)?;
            sources.push(format!("local: {local_rel}"));
        }
    }

    // 5. Process environment variables (`UNSLOPPY_*`)
    let env_sources = apply_env_overrides(&mut cfg, &mut has_explicit_feature_flags)?;
    sources.extend(env_sources);

    cfg.rust_feature_selection = build_feature_selection(has_explicit_feature_flags)?;
    Ok((cfg, sources))
}

fn resolve_global_config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::config_dir)?;
    for rel in ["unsloppy/config.toml", "unsloppy/unsloppy.toml"] {
        let candidate = base.join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn read_config_file(path: &Path) -> Result<String, ConfigError> {
    fs::read_to_string(path).map_err(|source| ConfigError::ReadFile {
        path: path.to_path_buf(),
        source,
    })
}

/// Parses `unsloppy.toml` source text into `RepoConfig`.
///
/// # Errors
/// Returns [`ConfigError`] describing the syntax or validation failure.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used by unit tests and crate callers")
)]
pub(crate) fn parse_repo_config(raw: &str) -> Result<RepoConfig, ConfigError> {
    let mut cfg = RepoConfig::default();
    let mut features_state = (false, false, Vec::new());
    let parsed = parse_raw_repo_config(raw, CONFIG_FILE_PRIMARY)?;
    apply_raw_config(&mut cfg, &mut features_state, parsed)?;
    cfg.rust_feature_selection = build_feature_selection(features_state)?;
    Ok(cfg)
}

fn parse_raw_repo_config(raw: &str, source_label: &str) -> Result<RawRepoConfig, ConfigError> {
    toml::from_str(raw).map_err(|source| ConfigError::ParseConfigToml {
        source_label: source_label.to_owned(),
        source,
    })
}

fn apply_raw_config(
    cfg: &mut RepoConfig,
    feat_state: &mut (bool, bool, Vec<String>),
    mut parsed: RawRepoConfig,
) -> Result<(), ConfigError> {
    if let Some(langs) = parsed.languages.take() {
        cfg.languages = parse_languages(&langs)?;
    }
    cfg.max_prod_file_lines = validate_positive_limit(
        "max_prod_file_lines",
        parsed.max_prod_file_lines,
        cfg.max_prod_file_lines,
    )?;
    if !parsed.max_prod_file_lines_by_lang.is_empty() {
        let overlay = parse_lang_limits(
            "max_prod_file_lines_by_lang",
            &parsed.max_prod_file_lines_by_lang,
        )?;
        cfg.max_prod_file_lines_by_lang.extend(overlay);
    }
    cfg.max_fn_lines =
        validate_positive_limit("max_fn_lines", parsed.max_fn_lines, cfg.max_fn_lines)?;
    if !parsed.max_fn_lines_by_lang.is_empty() {
        let overlay = parse_lang_limits("max_fn_lines_by_lang", &parsed.max_fn_lines_by_lang)?;
        cfg.max_fn_lines_by_lang.extend(overlay);
    }
    cfg.max_dir_files =
        validate_positive_limit("max_dir_files", parsed.max_dir_files, cfg.max_dir_files)?;
    if let Some(v) = parsed.layer_order.take() {
        cfg.layer_order = v;
    }
    if let Some(v) = parsed.crate_order.take() {
        cfg.crate_order = v;
    }
    if let Some(v) = parsed.ts_layer_order.take() {
        cfg.ts_layer_order = v;
    }
    if let Some(v) = parsed.ts_tla_specs.take() {
        cfg.ts_tla_specs = v;
    }
    if let Some(v) = parsed.exclude_dirs.take() {
        cfg.exclude_dirs = v;
    }
    if let Some(v) = parsed.disabled_rules.take() {
        cfg.disabled_rules = v;
    }
    if !parsed.exceptions.is_empty() {
        let extra = parse_rule_exceptions(std::mem::take(&mut parsed.exceptions))?;
        cfg.exceptions.extend(extra);
    }
    if let Some(v) = parsed.wire_dto_types.take() {
        cfg.wire_dto_types = v;
    }
    if let Some(v) = parsed.wire_client_dirs.take() {
        cfg.wire_client_dirs = v;
    }
    if let Some(all) = parsed.rust_all_features {
        feat_state.0 = all;
    }
    if let Some(no_def) = parsed.rust_no_default_features {
        feat_state.1 = no_def;
    }
    if let Some(feats) = parsed.rust_features.take() {
        feat_state.2 = feats;
    }
    if let Some(target) = parsed.rust_target.take() {
        cfg.rust_target = validate_rust_target(Some(target))?;
    }
    if let Some(checks) = parsed.rust_deep_checks.take() {
        cfg.rust_deep_checks = parse_rust_deep_checks(&checks)?;
    }
    if parsed.rust_min_coverage_lines.is_some() {
        cfg.rust_min_coverage_lines = validate_min_coverage_lines(parsed.rust_min_coverage_lines)?;
    }
    if !parsed.custom_rules.is_empty() {
        let extra = parse_custom_rules(std::mem::take(&mut parsed.custom_rules))?;
        cfg.custom_rules.extend(extra);
    }
    if let Some(am) = parsed.auditmysite.take() {
        cfg.auditmysite = Some(am);
    }
    Ok(())
}

fn apply_mise_config(
    cfg: &mut RepoConfig,
    feat_state: &mut (bool, bool, Vec<String>),
    raw: &str,
    label: &str,
) -> Result<bool, ConfigError> {
    let table: toml::Value = toml::from_str(raw).map_err(|source| ConfigError::ParseMiseToml {
        source_label: label.to_owned(),
        source,
    })?;
    let mut touched = false;

    let settings_tbl = table
        .get("settings")
        .and_then(|s| s.get("unsloppy"))
        .or_else(|| table.get("unsloppy"));
    if let Some(sub) = settings_tbl {
        let sub_str = toml::to_string(sub).unwrap_or_default();
        if !sub_str.trim().is_empty() {
            let parsed = parse_raw_repo_config(&sub_str, &format!("{label} [settings.unsloppy]"))?;
            apply_raw_config(cfg, feat_state, parsed)?;
            touched = true;
        }
    }

    if let Some(env_tbl) = table.get("env").and_then(toml::Value::as_table) {
        let get_str = |suffix: &str| -> Option<String> {
            env_tbl
                .get(&format!("UNSLOPPY_{suffix}"))
                .and_then(|v| match v {
                    toml::Value::String(s) => Some(s.clone()),
                    toml::Value::Integer(n) => Some(n.to_string()),
                    toml::Value::Boolean(b) => Some(b.to_string()),
                    _ => None,
                })
        };
        let applied = apply_kv_overrides(cfg, feat_state, get_str, label)?;
        if applied {
            touched = true;
        }
    }
    Ok(touched)
}

fn apply_env_overrides(
    cfg: &mut RepoConfig,
    feat_state: &mut (bool, bool, Vec<String>),
) -> Result<Vec<String>, ConfigError> {
    let mut sources = Vec::new();
    let applied = apply_kv_overrides(cfg, feat_state, env_var, "env")?;
    if applied {
        sources.push("env: UNSLOPPY_*".to_string());
    }
    Ok(sources)
}

fn split_csv(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_env_bool(raw: &str, key: &str, source: &str) -> Result<bool, ConfigError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        other => Err(ConfigError::Validation(format!(
            "Invalid {source} value '{other}' for UNSLOPPY_{key}: expected true/false or 1/0."
        ))),
    }
}

fn apply_kv_overrides<F>(
    cfg: &mut RepoConfig,
    feat_state: &mut (bool, bool, Vec<String>),
    get: F,
    source: &str,
) -> Result<bool, ConfigError>
where
    F: Fn(&str) -> Option<String>,
{
    let mut touched = false;
    if let Some(raw) = get("LANGUAGES") {
        cfg.languages = parse_languages(&split_csv(&raw))?;
        touched = true;
    }
    if let Some(raw) = get("MAX_PROD_FILE_LINES") {
        let parsed: usize =
            raw.trim()
                .parse()
                .map_err(|parse_err| ConfigError::InvalidIntOverride {
                    source_label: source.to_owned(),
                    key: "MAX_PROD_FILE_LINES",
                    raw: raw.clone(),
                    expected: "positive integer",
                    source: parse_err,
                })?;
        cfg.max_prod_file_lines =
            validate_positive_limit("max_prod_file_lines", Some(parsed), cfg.max_prod_file_lines)?;
        touched = true;
    }
    if let Some(raw) = get("MAX_FN_LINES") {
        let parsed: usize =
            raw.trim()
                .parse()
                .map_err(|parse_err| ConfigError::InvalidIntOverride {
                    source_label: source.to_owned(),
                    key: "MAX_FN_LINES",
                    raw: raw.clone(),
                    expected: "positive integer",
                    source: parse_err,
                })?;
        cfg.max_fn_lines = validate_positive_limit("max_fn_lines", Some(parsed), cfg.max_fn_lines)?;
        touched = true;
    }
    if let Some(raw) = get("MAX_DIR_FILES") {
        let parsed: usize =
            raw.trim()
                .parse()
                .map_err(|parse_err| ConfigError::InvalidIntOverride {
                    source_label: source.to_owned(),
                    key: "MAX_DIR_FILES",
                    raw: raw.clone(),
                    expected: "positive integer",
                    source: parse_err,
                })?;
        cfg.max_dir_files =
            validate_positive_limit("max_dir_files", Some(parsed), cfg.max_dir_files)?;
        touched = true;
    }
    if let Some(raw) = get("EXCLUDE_DIRS") {
        cfg.exclude_dirs = split_csv(&raw);
        touched = true;
    }
    if let Some(raw) = get("DISABLED_RULES") {
        cfg.disabled_rules = split_csv(&raw);
        touched = true;
    }
    if let Some(raw) = get("RUST_ALL_FEATURES") {
        feat_state.0 = parse_env_bool(&raw, "RUST_ALL_FEATURES", source)?;
        touched = true;
    }
    if let Some(raw) = get("RUST_NO_DEFAULT_FEATURES") {
        feat_state.1 = parse_env_bool(&raw, "RUST_NO_DEFAULT_FEATURES", source)?;
        touched = true;
    }
    if let Some(raw) = get("RUST_FEATURES") {
        feat_state.2 = split_csv(&raw);
        touched = true;
    }
    if let Some(raw) = get("RUST_TARGET") {
        cfg.rust_target = validate_rust_target(Some(raw))?;
        touched = true;
    }
    if let Some(raw) = get("RUST_DEEP_CHECKS") {
        cfg.rust_deep_checks = parse_rust_deep_checks(&split_csv(&raw))?;
        touched = true;
    }
    if let Some(raw) = get("RUST_MIN_COVERAGE_LINES") {
        let parsed: u8 =
            raw.trim()
                .parse()
                .map_err(|parse_err| ConfigError::InvalidIntOverride {
                    source_label: source.to_owned(),
                    key: "RUST_MIN_COVERAGE_LINES",
                    raw: raw.clone(),
                    expected: "1..=100",
                    source: parse_err,
                })?;
        cfg.rust_min_coverage_lines = validate_min_coverage_lines(Some(parsed))?;
        touched = true;
    }
    Ok(touched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{DefaultFeaturesMode, Lang, RustFeatureSelection};

    #[test]
    fn parses_full_unsloppy_toml() {
        let cfg = parse_repo_config(
            r#"
languages = ["rust", "go"]
max_prod_file_lines = 500
layer_order = ["core", "pack", "cli"]
ts_layer_order = ["domain", "app", "ui"]
ts_tla_specs = ["src/counter.ts"]
exclude_dirs = ["fixtures"]
disabled_rules = []
"#,
        )
        .expect("parse repo config");
        assert_eq!(cfg.languages, vec![Lang::Rust, Lang::Go]);
        assert_eq!(cfg.max_prod_file_lines, 500);
        assert_eq!(cfg.layer_order, vec!["core", "pack", "cli"]);
        assert_eq!(cfg.ts_layer_order, vec!["domain", "app", "ui"]);
        assert_eq!(cfg.ts_tla_specs, vec!["src/counter.ts"]);
        assert_eq!(cfg.exclude_dirs, vec!["fixtures"]);

        let poly = parse_repo_config(
            "max_prod_file_lines = 800\n[max_prod_file_lines_by_lang]\ngo = 450\n",
        )
        .expect("parse repo config");
        assert_eq!(poly.max_lines_for(Lang::Rust), 800);
        assert_eq!(poly.max_lines_for(Lang::Go), 450);
        assert_eq!(poly.max_fn_lines_for(Lang::Rust), 200);
        assert_eq!(poly.max_dir_files, 25);

        let custom = parse_repo_config(
            "max_fn_lines = 90\nmax_dir_files = 12\n[max_fn_lines_by_lang]\ngo = 60\n",
        )
        .expect("parse repo config");
        assert_eq!(custom.max_fn_lines_for(Lang::Rust), 90);
        assert_eq!(custom.max_fn_lines_for(Lang::Go), 60);
        assert_eq!(custom.max_dir_files, 12);
        assert!(parse_repo_config("max_fn_lines = 0\n").is_err());
        assert!(parse_repo_config("max_dir_files = 0\n").is_err());
    }

    #[test]
    fn rejects_unknown_key_with_helpful_hint() {
        let err =
            parse_repo_config("bogus = 1").expect_err("invalid repo config should fail parsing");
        assert!(err.to_string().contains("Allowed keys"), "got: {err}");
    }

    #[test]
    fn parses_rust_feature_settings_and_rejects_contradictions() {
        let ok = parse_repo_config(
            "rust_no_default_features = true\nrust_features = [\"serde\", \"tokio\"]\n",
        )
        .expect("parse repo config");
        assert_eq!(
            ok.rust_feature_selection,
            RustFeatureSelection::Selected {
                default_features: DefaultFeaturesMode::DisableDefault,
                features: vec!["serde".to_string(), "tokio".to_string()],
            }
        );
        assert!(
            parse_repo_config("rust_all_features = true\nrust_features = [\"foo\"]\n").is_err()
        );
    }

    #[test]
    fn layered_config_reads_mise_project_and_local_overrides() {
        let temp_dir = tempfile::tempdir().expect("create temp directory");
        let dir = temp_dir.path();
        fs::write(
            dir.join("mise.toml"),
            "[env]\nUNSLOPPY_MAX_PROD_FILE_LINES = \"700\"\nUNSLOPPY_EXCLUDE_DIRS = \"gen,vendor\"\n",
        )
        .expect("write test fixture file");
        fs::write(dir.join("unsloppy.toml"), "max_prod_file_lines = 600\n")
            .expect("write test fixture file");
        fs::write(
            dir.join("unsloppy.local.toml"),
            "disabled_rules = [\"RUST_CLONE_DENSITY\"]\n",
        )
        .expect("write test fixture file");

        let (cfg, sources) = load_repo_config_with_sources(dir).expect("load repo config");
        assert_eq!(cfg.max_prod_file_lines, 600);
        assert_eq!(cfg.exclude_dirs, vec!["gen", "vendor"]);
        assert_eq!(cfg.disabled_rules, vec!["RUST_CLONE_DENSITY"]);
        assert!(sources.iter().any(|s| s.contains("mise.toml")));
        assert!(sources.iter().any(|s| s.contains("unsloppy.toml")));
        assert!(sources.iter().any(|s| s.contains("unsloppy.local.toml")));
    }
}
