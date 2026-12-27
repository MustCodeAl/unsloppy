//! Layered configuration loader for `unsloppy` (defaults < global < `mise` < project < local < env).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::custom_rule::{RawCustomRule, parse_custom_rules};
use crate::time::{ExpiryCheck, check_expiry};
use crate::types::{DefaultFeaturesMode, Lang, RepoConfig, RuleException, RustFeatureSelection};

const ALLOWED_KEYS: &str = "languages, max_prod_file_lines, max_prod_file_lines_by_lang, layer_order, crate_order, ts_layer_order, ts_tla_specs, exclude_dirs, disabled_rules, exceptions, wire_dto_types, wire_client_dirs, rust_features, rust_all_features, rust_no_default_features, rust_target, rust_deep_checks, rust_min_coverage_lines, custom_rules";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawRuleException {
    rule: String,
    paths: Vec<String>,
    reason: String,
    expires_on: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct RawRepoConfig {
    languages: Option<Vec<String>>,
    max_prod_file_lines: Option<usize>,
    max_prod_file_lines_by_lang: BTreeMap<String, usize>,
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
}

/// Primary configuration filename (`unsloppy.toml`), with legacy fallback (`deslop.toml`).
pub const CONFIG_FILE_PRIMARY: &str = "unsloppy.toml";
/// Legacy configuration filename supported transparently for smooth migration.
pub const CONFIG_FILE_LEGACY: &str = "deslop.toml";
/// Primary hidden state directory (`.unsloppy`), with legacy read fallback (`.deslop`).
pub const STATE_DIR_PRIMARY: &str = ".unsloppy";
/// Legacy hidden state directory supported transparently for read fallback.
pub const STATE_DIR_LEGACY: &str = ".deslop";

/// Resolves the existing project config path (`unsloppy.toml`, `.unsloppy/config.toml`, `.unsloppy.toml`,
/// falling back to `deslop.toml`).
#[must_use]
pub fn resolve_config_path(root: &Path) -> Option<PathBuf> {
    for rel in [
        CONFIG_FILE_PRIMARY,
        ".unsloppy/config.toml",
        ".unsloppy.toml",
        CONFIG_FILE_LEGACY,
    ] {
        let candidate = root.join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Resolves a state file under `.unsloppy/<rel_name>` with graceful read fallback to `.deslop/<rel_name>`.
#[must_use]
pub fn resolve_state_file(root: &Path, rel_name: &str) -> Option<(String, PathBuf)> {
    let primary_rel = format!("{STATE_DIR_PRIMARY}/{rel_name}");
    let primary = root.join(&primary_rel);
    if primary.is_file() {
        return Some((primary_rel, primary));
    }
    let legacy_rel = format!("{STATE_DIR_LEGACY}/{rel_name}");
    let legacy = root.join(&legacy_rel);
    if legacy.is_file() {
        return Some((legacy_rel, legacy));
    }
    None
}

/// Reads an environment variable preferring `UNSLOPPY_<SUFFIX>` with fallback to `DESLOP_<SUFFIX>`.
#[must_use]
pub fn env_var_with_legacy(suffix: &str) -> Option<String> {
    let primary = format!("UNSLOPPY_{suffix}");
    if let Ok(val) = std::env::var(&primary) {
        return Some(val);
    }
    let legacy = format!("DESLOP_{suffix}");
    std::env::var(&legacy).ok()
}

/// Returns `true` when either `UNSLOPPY_<SUFFIX>` or legacy `DESLOP_<SUFFIX>` is set in the environment.
#[must_use]
pub fn env_flag_with_legacy(suffix: &str) -> bool {
    std::env::var_os(format!("UNSLOPPY_{suffix}")).is_some()
        || std::env::var_os(format!("DESLOP_{suffix}")).is_some()
}

/// Loads layered configuration for `root` across global config, `mise` files, project files,
/// local overrides, and `UNSLOPPY_*` environment variables.
///
/// # Errors
/// Returns a self-explanatory message if any discovered config file has invalid syntax or unknown keys.
pub fn load_repo_config(root: &Path) -> Result<RepoConfig, String> {
    load_repo_config_with_sources(root).map(|(cfg, _)| cfg)
}

/// Loads layered configuration for `root` and returns the ordered list of active config sources
/// (from lowest to highest precedence).
///
/// Precedence order:
/// 1. Built-in defaults
/// 2. User global config (`$XDG_CONFIG_HOME/unsloppy/config.toml` or `~/.config/unsloppy/config.toml`)
/// 3. Project `mise` files (`mise.toml`, `.mise.toml`, `mise.local.toml`: `[settings.unsloppy]` & `[env]` `UNSLOPPY_*`)
/// 4. Project config (`$UNSLOPPY_CONFIG`, `unsloppy.toml`, `.unsloppy/config.toml`, `.unsloppy.toml`, or legacy `deslop.toml`)
/// 5. Project local override (`unsloppy.local.toml`, `.unsloppy/config.local.toml`)
/// 6. Process environment variables (`UNSLOPPY_*` / legacy `DESLOP_*`)
///
/// # Errors
/// Returns a self-explanatory message if any discovered config file has invalid syntax or invalid values.
pub fn load_repo_config_with_sources(root: &Path) -> Result<(RepoConfig, Vec<String>), String> {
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
    let project_cfg = env_var_with_legacy("CONFIG")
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

    // 5. Process environment variables (`UNSLOPPY_*` / legacy `DESLOP_*`)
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

fn read_config_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|err| {
        format!(
            "Could not read '{}': {err}. Fix file permissions or check the path.",
            path.display()
        )
    })
}

/// Parses `unsloppy.toml` source text into `RepoConfig`.
///
/// # Errors
/// Reports the syntax or field error alongside the allowed configuration keys.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used by unit tests and crate callers")
)]
pub(crate) fn parse_repo_config(raw: &str) -> Result<RepoConfig, String> {
    let mut cfg = RepoConfig::default();
    let mut features_state = (false, false, Vec::new());
    let parsed = parse_raw_repo_config(raw, CONFIG_FILE_PRIMARY)?;
    apply_raw_config(&mut cfg, &mut features_state, parsed)?;
    cfg.rust_feature_selection = build_feature_selection(features_state)?;
    Ok(cfg)
}

fn parse_raw_repo_config(raw: &str, source_label: &str) -> Result<RawRepoConfig, String> {
    toml::from_str(raw)
        .map_err(|err| format!("Invalid {source_label}: {err}. Allowed keys: {ALLOWED_KEYS}."))
}

fn apply_raw_config(
    cfg: &mut RepoConfig,
    feat_state: &mut (bool, bool, Vec<String>),
    mut parsed: RawRepoConfig,
) -> Result<(), String> {
    if let Some(langs) = parsed.languages.take() {
        cfg.languages = parse_languages(&langs)?;
    }
    cfg.max_prod_file_lines =
        validate_max_lines(parsed.max_prod_file_lines, cfg.max_prod_file_lines)?;
    if !parsed.max_prod_file_lines_by_lang.is_empty() {
        let overlay = parse_max_lines_by_lang(&parsed.max_prod_file_lines_by_lang)?;
        cfg.max_prod_file_lines_by_lang.extend(overlay);
    }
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
    Ok(())
}

fn apply_mise_config(
    cfg: &mut RepoConfig,
    feat_state: &mut (bool, bool, Vec<String>),
    raw: &str,
    label: &str,
) -> Result<bool, String> {
    let table: toml::Value =
        toml::from_str(raw).map_err(|err| format!("Invalid {label}: {err}."))?;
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
                .or_else(|| env_tbl.get(&format!("DESLOP_{suffix}")))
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
) -> Result<Vec<String>, String> {
    let mut sources = Vec::new();
    let applied = apply_kv_overrides(cfg, feat_state, env_var_with_legacy, "env")?;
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

fn parse_env_bool(raw: &str, key: &str, source: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        other => Err(format!(
            "Invalid {source} value '{other}' for UNSLOPPY_{key}: expected true/false or 1/0."
        )),
    }
}

fn apply_kv_overrides<F>(
    cfg: &mut RepoConfig,
    feat_state: &mut (bool, bool, Vec<String>),
    get: F,
    source: &str,
) -> Result<bool, String>
where
    F: Fn(&str) -> Option<String>,
{
    let mut touched = false;
    if let Some(raw) = get("LANGUAGES") {
        cfg.languages = parse_languages(&split_csv(&raw))?;
        touched = true;
    }
    if let Some(raw) = get("MAX_PROD_FILE_LINES") {
        let parsed: usize = raw.trim().parse().map_err(|err| {
            format!("Invalid {source} value '{raw}' for UNSLOPPY_MAX_PROD_FILE_LINES ({err}): expected positive integer.")
        })?;
        cfg.max_prod_file_lines = validate_max_lines(Some(parsed), cfg.max_prod_file_lines)?;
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
        let parsed: u8 = raw.trim().parse().map_err(|err| {
            format!("Invalid {source} value '{raw}' for UNSLOPPY_RUST_MIN_COVERAGE_LINES ({err}): expected 1..=100.")
        })?;
        cfg.rust_min_coverage_lines = validate_min_coverage_lines(Some(parsed))?;
        touched = true;
    }
    Ok(touched)
}

fn parse_languages(items: &[String]) -> Result<Vec<Lang>, String> {
    let mut out = Vec::new();
    for item in items {
        let lang = Lang::parse(item).ok_or_else(|| {
            format!(
                "Invalid unsloppy config: unknown language '{item}'. Supported values are rust, go, typescript."
            )
        })?;
        if !out.contains(&lang) {
            out.push(lang);
        }
    }
    Ok(out)
}

fn parse_rule_exceptions(raw: Vec<RawRuleException>) -> Result<Vec<RuleException>, String> {
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let rule = item.rule.trim().to_string();
        if rule.len() < 4
            || !rule
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(format!(
                "Invalid unsloppy.toml exceptions.rule '{rule}': expected an uppercase rule ID (for example, `RUST_RAW_BOOL_PARAM` or `DESLOPFY_BLANKET_EXPECT`)."
            ));
        }
        let paths: Vec<String> = item
            .paths
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        if paths.is_empty() {
            return Err(format!(
                "Invalid unsloppy.toml exceptions entry for '{rule}': `paths` must list at least one relative file path, directory prefix, or glob (use `disabled_rules` only for intentional repo-wide disables)."
            ));
        }
        let reason = item.reason.trim().to_string();
        if reason.chars().count() < 12 {
            return Err(format!(
                "Invalid unsloppy.toml exceptions entry for '{rule}': `reason` must be >= 12 characters explaining the concrete technical invariant."
            ));
        }
        let expires_on = item
            .expires_on
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref exp) = expires_on
            && check_expiry(exp, exp) == ExpiryCheck::InvalidDate
        {
            return Err(format!(
                "Invalid unsloppy.toml exceptions entry for '{rule}': `expires_on` '{exp}' must use YYYY-MM-DD format."
            ));
        }
        out.push(RuleException {
            rule,
            paths,
            reason,
            expires_on,
        });
    }
    Ok(out)
}

fn validate_max_lines(explicit: Option<usize>, default_val: usize) -> Result<usize, String> {
    let Some(limit) = explicit else {
        return Ok(default_val);
    };
    if limit == 0 {
        return Err(
            "Invalid unsloppy config: `max_prod_file_lines` must be at least 1.".to_string(),
        );
    }
    Ok(limit)
}

fn parse_max_lines_by_lang(raw: &BTreeMap<String, usize>) -> Result<BTreeMap<Lang, usize>, String> {
    let mut out = BTreeMap::new();
    for (lang_key, &limit) in raw {
        let lang = Lang::parse(lang_key).ok_or_else(|| {
            format!(
                "Invalid unsloppy config: unknown language '{lang_key}' in `max_prod_file_lines_by_lang`. Supported values are rust, go, typescript."
            )
        })?;
        if limit == 0 {
            return Err(format!(
                "Invalid unsloppy config: `max_prod_file_lines_by_lang.{lang_key}` must be at least 1."
            ));
        }
        out.insert(lang, limit);
    }
    Ok(out)
}

fn build_feature_selection(
    feat_state: (bool, bool, Vec<String>),
) -> Result<RustFeatureSelection, String> {
    let (all_features, no_default_features, features) = feat_state;
    if all_features && (!features.is_empty() || no_default_features) {
        return Err(
            "Invalid unsloppy config: `rust_all_features = true` cannot be combined with `rust_features` or `rust_no_default_features = true`."
                .to_string(),
        );
    }
    if all_features {
        Ok(RustFeatureSelection::AllFeatures)
    } else if no_default_features || !features.is_empty() {
        let default_features = if no_default_features {
            DefaultFeaturesMode::DisableDefault
        } else {
            DefaultFeaturesMode::IncludeDefault
        };
        Ok(RustFeatureSelection::Selected {
            default_features,
            features,
        })
    } else {
        Ok(RustFeatureSelection::Default)
    }
}

fn parse_rust_deep_checks(items: &[String]) -> Result<Vec<String>, String> {
    let all = crate::tools::all_deep_check_keys();
    let mut out = Vec::new();
    for raw in items {
        let norm = raw.trim().to_ascii_lowercase();
        if norm == "all" {
            for &name in &all {
                if !out.iter().any(|existing| existing == name) {
                    out.push(name.to_string());
                }
            }
            continue;
        }
        let Some(canonical) = crate::tools::resolve_deep_check_key(&norm) else {
            return Err(format!(
                "Invalid unsloppy config: unknown entry '{raw}' in `rust_deep_checks`. Supported values: {}, all.",
                all.join(", ")
            ));
        };
        if !out.iter().any(|existing| existing == canonical) {
            out.push(canonical.to_string());
        }
    }
    Ok(out)
}

fn validate_rust_target(val: Option<String>) -> Result<Option<String>, String> {
    let Some(raw) = val else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Invalid unsloppy config: `rust_target` must not be empty.".to_string());
    }
    if trimmed.starts_with('-') || trimmed.chars().any(char::is_whitespace) {
        return Err(format!(
            "Invalid unsloppy config: `rust_target` ('{trimmed}') must be a target triple like `x86_64-unknown-linux-gnu`."
        ));
    }
    Ok(Some(trimmed.to_string()))
}

fn validate_min_coverage_lines(val: Option<u8>) -> Result<Option<u8>, String> {
    let Some(pct) = val else {
        return Ok(None);
    };
    if !(1..=100).contains(&pct) {
        return Err(format!(
            "Invalid unsloppy config: `rust_min_coverage_lines` must be between 1 and 100 (got {pct})."
        ));
    }
    Ok(Some(pct))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        .unwrap();
        assert_eq!(cfg.languages, vec![Lang::Rust, Lang::Go]);
        assert_eq!(cfg.max_prod_file_lines, 500);
        assert_eq!(cfg.layer_order, vec!["core", "pack", "cli"]);
        assert_eq!(cfg.ts_layer_order, vec!["domain", "app", "ui"]);
        assert_eq!(cfg.ts_tla_specs, vec!["src/counter.ts"]);
        assert_eq!(cfg.exclude_dirs, vec!["fixtures"]);

        let poly = parse_repo_config(
            "max_prod_file_lines = 800\n[max_prod_file_lines_by_lang]\ngo = 450\n",
        )
        .unwrap();
        assert_eq!(poly.max_lines_for(Lang::Rust), 800);
        assert_eq!(poly.max_lines_for(Lang::Go), 450);
    }

    #[test]
    fn rejects_unknown_key_with_helpful_hint() {
        let err = parse_repo_config("bogus = 1").unwrap_err();
        assert!(err.contains("Allowed keys"), "got: {err}");
    }

    #[test]
    fn parses_rust_feature_settings_and_rejects_contradictions() {
        let ok = parse_repo_config(
            "rust_no_default_features = true\nrust_features = [\"serde\", \"tokio\"]\n",
        )
        .unwrap();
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
        let dir = std::env::temp_dir().join(format!("unsloppy-layered-cfg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("mise.toml"),
            "[env]\nUNSLOPPY_MAX_PROD_FILE_LINES = \"700\"\nUNSLOPPY_EXCLUDE_DIRS = \"gen,vendor\"\n",
        )
        .unwrap();
        fs::write(dir.join("unsloppy.toml"), "max_prod_file_lines = 600\n").unwrap();
        fs::write(
            dir.join("unsloppy.local.toml"),
            "disabled_rules = [\"RUST_CLONE_DENSITY\"]\n",
        )
        .unwrap();

        let (cfg, sources) = load_repo_config_with_sources(&dir).unwrap();
        assert_eq!(cfg.max_prod_file_lines, 600);
        assert_eq!(cfg.exclude_dirs, vec!["gen", "vendor"]);
        assert_eq!(cfg.disabled_rules, vec!["RUST_CLONE_DENSITY"]);
        assert!(sources.iter().any(|s| s.contains("mise.toml")));
        assert!(sources.iter().any(|s| s.contains("unsloppy.toml")));
        assert!(sources.iter().any(|s| s.contains("unsloppy.local.toml")));

        let _ = fs::remove_dir_all(&dir);
    }
}
