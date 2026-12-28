//! Semantic validation helpers for layered `unsloppy` configuration fields.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::config_error::ConfigError;
use crate::time::{ExpiryCheck, check_expiry};
use crate::types::{DefaultFeaturesMode, Lang, RuleException, RustFeatureSelection};

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct RawRuleException {
    rule: String,
    paths: Vec<String>,
    reason: String,
    expires_on: Option<String>,
}

pub(crate) fn parse_languages(items: &[String]) -> Result<Vec<Lang>, ConfigError> {
    let mut out = Vec::new();
    for item in items {
        let lang = Lang::parse(item).ok_or_else(|| {
            ConfigError::Validation(format!(
                "Invalid unsloppy config: unknown language '{item}'. Supported values are rust, go, typescript."
            ))
        })?;
        if !out.contains(&lang) {
            out.push(lang);
        }
    }
    Ok(out)
}

pub(crate) fn parse_rule_exceptions(
    raw: Vec<RawRuleException>,
) -> Result<Vec<RuleException>, ConfigError> {
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let rule = item.rule.trim().to_string();
        if rule.len() < 4
            || !rule
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(ConfigError::Validation(format!(
                "Invalid unsloppy.toml exceptions.rule '{rule}': expected an uppercase rule ID (for example, `RUST_RAW_BOOL_PARAM` or `DESLOPFY_BLANKET_EXPECT`)."
            )));
        }
        let paths: Vec<String> = item
            .paths
            .into_iter()
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        if paths.is_empty() {
            return Err(ConfigError::Validation(format!(
                "Invalid unsloppy.toml exceptions entry for '{rule}': `paths` must list at least one relative file path, directory prefix, or glob (use `disabled_rules` only for intentional repo-wide disables)."
            )));
        }
        let reason = item.reason.trim().to_string();
        if reason.chars().count() < 12 {
            return Err(ConfigError::Validation(format!(
                "Invalid unsloppy.toml exceptions entry for '{rule}': `reason` must be >= 12 characters explaining the concrete technical invariant."
            )));
        }
        let expires_on = item
            .expires_on
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref exp) = expires_on
            && check_expiry(exp, exp) == ExpiryCheck::InvalidDate
        {
            return Err(ConfigError::Validation(format!(
                "Invalid unsloppy.toml exceptions entry for '{rule}': `expires_on` '{exp}' must use YYYY-MM-DD format."
            )));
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

pub(crate) fn validate_positive_limit(
    field_name: &str,
    explicit: Option<usize>,
    default_val: usize,
) -> Result<usize, ConfigError> {
    let Some(limit) = explicit else {
        return Ok(default_val);
    };
    if limit == 0 {
        return Err(ConfigError::Validation(format!(
            "Invalid unsloppy config: `{field_name}` must be at least 1."
        )));
    }
    Ok(limit)
}

pub(crate) fn parse_lang_limits(
    field_name: &str,
    raw: &BTreeMap<String, usize>,
) -> Result<BTreeMap<Lang, usize>, ConfigError> {
    let mut out = BTreeMap::new();
    for (lang_key, &limit) in raw {
        let lang = Lang::parse(lang_key).ok_or_else(|| {
            ConfigError::Validation(format!(
                "Invalid unsloppy config: unknown language '{lang_key}' in `{field_name}`. Supported values are rust, go, typescript."
            ))
        })?;
        if limit == 0 {
            return Err(ConfigError::Validation(format!(
                "Invalid unsloppy config: `{field_name}.{lang_key}` must be at least 1."
            )));
        }
        out.insert(lang, limit);
    }
    Ok(out)
}

pub(crate) fn build_feature_selection(
    feat_state: (bool, bool, Vec<String>),
) -> Result<RustFeatureSelection, ConfigError> {
    let (all_features, no_default_features, features) = feat_state;
    if all_features && (!features.is_empty() || no_default_features) {
        return Err(ConfigError::Validation(
            "Invalid unsloppy config: `rust_all_features = true` cannot be combined with `rust_features` or `rust_no_default_features = true`."
                .to_string(),
        ));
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

pub(crate) fn parse_rust_deep_checks(items: &[String]) -> Result<Vec<String>, ConfigError> {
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
            return Err(ConfigError::Validation(format!(
                "Invalid unsloppy config: unknown entry '{raw}' in `rust_deep_checks`. Supported values: {}, all.",
                all.join(", ")
            )));
        };
        if !out.iter().any(|existing| existing == canonical) {
            out.push(canonical.to_string());
        }
    }
    Ok(out)
}

pub(crate) fn validate_rust_target(val: Option<String>) -> Result<Option<String>, ConfigError> {
    let Some(raw) = val else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::Validation(
            "Invalid unsloppy config: `rust_target` must not be empty.".to_string(),
        ));
    }
    if trimmed.starts_with('-') || trimmed.chars().any(char::is_whitespace) {
        return Err(ConfigError::Validation(format!(
            "Invalid unsloppy config: `rust_target` ('{trimmed}') must be a target triple like `x86_64-unknown-linux-gnu`."
        )));
    }
    Ok(Some(trimmed.to_string()))
}

pub(crate) fn validate_min_coverage_lines(val: Option<u8>) -> Result<Option<u8>, ConfigError> {
    let Some(pct) = val else {
        return Ok(None);
    };
    if !(1..=100).contains(&pct) {
        return Err(ConfigError::Validation(format!(
            "Invalid unsloppy config: `rust_min_coverage_lines` must be between 1 and 100 (got {pct})."
        )));
    }
    Ok(Some(pct))
}
