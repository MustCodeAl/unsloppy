//! Optional external companion ingestion (`cargo-deslopfy`, `deslop-please`,
//! `tokensave`, and `anti-slop`) into `unsloppy`'s unified `Vec<Finding>` pipeline.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::Value;
use unsloppy_schema::config::env_flag;
use unsloppy_schema::types::{Finding, Lang, Layer, RepoConfig, Severity};
use unsloppy_store::SyncStore;
use unsloppy_sys::{binary_exists_on_path, run_command_bounded};

use crate::companion_antislop::collect_antislop_findings;
use crate::companion_cache::{
    CompanionFingerprints, is_rust_eco_input_path, load_companion_cache, save_companion_entries,
};
use crate::companion_deep_tools::collect_deep_companion_findings;
use crate::companion_deslop_please::collect_deslop_please_findings;
use crate::companion_rust_ecosystem::collect_rust_ecosystem_findings;
use crate::companion_select::CompanionMask;
use crate::companion_tokensave::collect_tokensave_findings;
use crate::companion_util::{
    WorkspaceFiles, extract_items_array, first_str, first_usize, nested_str, nested_usize,
    normalize_path, normalize_rule_id, parse_json_value, parse_severity,
};
use crate::pack::CompanionMode;

/// Input bundle controlling optional external companion execution during `run_check`.
pub(crate) struct CompanionRequest<'a> {
    pub(crate) root: &'a Path,
    pub(crate) workspace_files: WorkspaceFiles,
    pub(crate) changed_files: Option<&'a BTreeSet<&'a str>>,
    pub(crate) config: &'a RepoConfig,
    pub(crate) lang_filter: Option<Lang>,
    pub(crate) disabled_rules: &'a BTreeSet<&'a str>,
    pub(crate) fingerprints: &'a CompanionFingerprints,
    pub(crate) mode: CompanionMode,
    pub(crate) selection: CompanionMask,
    pub(crate) cached_only_mask: CompanionMask,
    pub(crate) store: Option<&'a SyncStore>,
}

const DESLOPFY_TIMEOUT_MS: u64 = 30_000;

const SKIPPED_PATH_PREFIXES: &[&str] = &[
    ".git/",
    "target/",
    "node_modules/",
    "dist/",
    "build/",
    "vendor/",
];

/// Collects normalized findings from installed companion tools (`cargo deslopfy --format json`,
/// `deslop-please --json`, `tokensave`, and `anti-slop`), honoring `lang_filter`, `changed_files`,
/// `exclude_dirs`, `disabled_rules`, and deduplication.
#[must_use]
pub(crate) fn collect_companion_findings(req: &CompanionRequest<'_>) -> Vec<Finding> {
    let CompanionRequest {
        root,
        workspace_files,
        changed_files,
        config,
        lang_filter,
        disabled_rules,
        fingerprints,
        mode,
        selection,
        cached_only_mask,
        store,
    } = *req;
    if env_flag("SKIP_EXTERNAL_FINDINGS") || mode == CompanionMode::Skip || selection.is_empty() {
        return Vec::new();
    }
    let cached_only = mode == CompanionMode::CachedOnly;

    let cached = if fingerprints.is_enabled() {
        load_companion_cache(root, store)
    } else {
        std::collections::BTreeMap::new()
    };
    if cached_only && cached.is_empty() {
        return Vec::new();
    }
    let cache_enabled = fingerprints.is_enabled();
    let run_rust = selection.contains(CompanionMask::DESLOPFY)
        && (lang_filter.is_none() || lang_filter == Some(Lang::Rust))
        && changed_files.is_none_or(has_rust_changes);
    let run_rust_eco = selection.contains(CompanionMask::RUST_ECO)
        && (lang_filter.is_none() || lang_filter == Some(Lang::Rust))
        && changed_files.is_none_or(has_rust_manifest_changes);
    let run_please = selection.contains(CompanionMask::DESLOP_PLEASE)
        && changed_files.is_none_or(has_code_changes);
    let run_tokensave = selection.contains(CompanionMask::TOKENSAVE);
    let run_antislop = selection.contains(CompanionMask::ANTISLOP);
    let run_deep = selection.contains(CompanionMask::DEEP)
        && !cached_only
        && !cached_only_mask.contains(CompanionMask::DEEP);

    let cache_ctx = CompanionCacheCtx {
        cached: &cached,
        cache_enabled,
        cached_only,
        cached_only_mask,
    };

    let (deslopfy_res, rust_eco_res, please_res, ts_res, antislop_res, deep_res) =
        std::thread::scope(|scope| {
            let h_deslopfy = run_rust.then(|| {
                scope.spawn(|| {
                    run_cached_companion(
                        &cache_ctx,
                        "deslopfy",
                        &fingerprints.deslopfy,
                        CompanionMask::DESLOPFY,
                        || collect_deslopfy_findings(root, changed_files),
                    )
                })
            });
            let h_rust_eco = run_rust_eco.then(|| {
                scope.spawn(|| {
                    run_cached_companion(
                        &cache_ctx,
                        "rust_eco",
                        &fingerprints.rust_eco,
                        CompanionMask::RUST_ECO,
                        || collect_rust_ecosystem_findings(root),
                    )
                })
            });
            let h_deep = run_deep.then(|| {
                scope
                    .spawn(|| collect_deep_companion_findings(root, config.rust_min_coverage_lines))
            });
            let h_please = run_please.then(|| {
                scope.spawn(|| {
                    run_cached_companion(
                        &cache_ctx,
                        "deslop_please",
                        &fingerprints.deslop_please,
                        CompanionMask::DESLOP_PLEASE,
                        || {
                            collect_deslop_please_findings(
                                root,
                                lang_filter,
                                config,
                                disabled_rules,
                            )
                        },
                    )
                })
            });
            let h_tokensave = run_tokensave.then(|| {
                scope.spawn(|| {
                    run_cached_companion(
                        &cache_ctx,
                        "tokensave",
                        &fingerprints.tokensave,
                        CompanionMask::TOKENSAVE,
                        || collect_tokensave_findings(root, workspace_files),
                    )
                })
            });
            let h_antislop = run_antislop.then(|| {
                scope.spawn(|| {
                    run_cached_companion(
                        &cache_ctx,
                        "antislop",
                        &fingerprints.antislop,
                        CompanionMask::ANTISLOP,
                        || collect_antislop_findings(root),
                    )
                })
            });

            (
                join_companion(h_deslopfy),
                join_companion(h_rust_eco),
                join_companion(h_please),
                join_companion(h_tokensave),
                join_companion(h_antislop),
                h_deep.and_then(|h| h.join().ok()).unwrap_or_default(),
            )
        });

    let batches = [
        ("deslopfy", deslopfy_res),
        ("rust_eco", rust_eco_res),
        ("deslop_please", please_res),
        ("tokensave", ts_res),
        ("antislop", antislop_res),
    ];
    if cache_enabled {
        let to_save: Vec<(&str, &str, &[Finding])> = batches
            .iter()
            .filter_map(|(key, (fresh_fp, batch))| {
                fresh_fp.as_deref().map(|fp| (*key, fp, batch.as_slice()))
            })
            .collect();
        save_companion_entries(root, store, &to_save);
    }
    let mut findings = Vec::new();
    for (_, (_, batch)) in batches {
        findings.extend(batch);
    }
    findings.extend(deep_res);

    filter_and_dedup_findings(
        findings,
        disabled_rules,
        &config.exclude_dirs,
        lang_filter,
        changed_files,
    )
}

struct CompanionCacheCtx<'a> {
    cached: &'a std::collections::BTreeMap<String, (String, Vec<Finding>)>,
    cache_enabled: bool,
    cached_only: bool,
    cached_only_mask: CompanionMask,
}

fn run_cached_companion(
    ctx: &CompanionCacheCtx<'_>,
    tool: &str,
    fp: &str,
    mask: CompanionMask,
    collect: impl FnOnce() -> Vec<Finding>,
) -> (Option<String>, Vec<Finding>) {
    if ctx.cache_enabled
        && !fp.is_empty()
        && let Some((saved_fp, items)) = ctx.cached.get(tool)
        && saved_fp == fp
    {
        return (None, items.clone());
    }
    if ctx.cached_only || ctx.cached_only_mask.contains(mask) {
        return (None, Vec::new());
    }
    let fresh = collect();
    let fresh_fp = ctx.cache_enabled.then(|| fp.to_owned());
    (fresh_fp, fresh)
}

fn join_companion(
    handle: Option<std::thread::ScopedJoinHandle<'_, (Option<String>, Vec<Finding>)>>,
) -> (Option<String>, Vec<Finding>) {
    handle
        .and_then(|h| h.join().ok())
        .unwrap_or((None, Vec::new()))
}

fn filter_and_dedup_findings(
    findings: Vec<Finding>,
    disabled_rules: &BTreeSet<&str>,
    exclude_dirs: &[String],
    lang_filter: Option<Lang>,
    changed_files: Option<&BTreeSet<&str>>,
) -> Vec<Finding> {
    let mut seen: BTreeSet<(String, String, usize)> = BTreeSet::new();
    findings
        .into_iter()
        .filter(|f| !disabled_rules.contains(f.rule_id.as_str()))
        .filter(|f| !is_excluded_path(&f.file, exclude_dirs))
        .filter(|f| lang_filter.is_none_or(|lang| f.lang == lang))
        .filter(|f| changed_files.is_none_or(|set| f.file == "." || set.contains(f.file.as_str())))
        .filter(|f| seen.insert((f.rule_id.clone(), f.file.clone(), f.line)))
        .collect()
}

fn has_rust_changes(changed: &BTreeSet<&str>) -> bool {
    changed.iter().any(|p| {
        p.ends_with(".rs")
            || p.ends_with("Cargo.toml")
            || p.ends_with("Cargo.lock")
            || p.ends_with("deslopfy.toml")
            || p.ends_with("deslopfy-baseline.toml")
    })
}

fn has_rust_manifest_changes(changed: &BTreeSet<&str>) -> bool {
    changed.iter().any(|p| is_rust_eco_input_path(p))
}

fn has_code_changes(changed: &BTreeSet<&str>) -> bool {
    changed.iter().any(|p| {
        p.ends_with(".rs")
            || p.ends_with(".go")
            || p.ends_with(".ts")
            || p.ends_with(".tsx")
            || p.ends_with(".js")
            || p.ends_with(".jsx")
            || p.ends_with(".py")
            || p.ends_with(".swift")
            || p.ends_with(".java")
            || p.ends_with(".kt")
            || p.ends_with(".c")
            || p.ends_with(".cc")
            || p.ends_with(".cpp")
            || p.ends_with(".h")
            || p.ends_with("Cargo.toml")
            || p.ends_with("go.mod")
            || p.ends_with("package.json")
            || p.ends_with(".deslop-please.allow")
    })
}

fn is_excluded_path(rel: &str, exclude_dirs: &[String]) -> bool {
    if matches!(
        rel,
        "." | ".tokensave" | "deslopfy.toml" | "deslopfy-baseline.toml" | ".deslop-please.allow"
    ) {
        return false;
    }
    if SKIPPED_PATH_PREFIXES
        .iter()
        .any(|prefix| rel.starts_with(prefix))
    {
        return true;
    }
    exclude_dirs.iter().any(|dir| {
        let trimmed = dir.trim().trim_matches('/');
        !trimmed.is_empty()
            && (rel == trimmed
                || rel
                    .strip_prefix(trimmed)
                    .is_some_and(|rest| rest.starts_with('/')))
    })
}

/// Runs `cargo deslopfy --format json` when `cargo-deslopfy` is installed in a Cargo workspace.
#[must_use]
pub(crate) fn collect_deslopfy_findings(
    root: &Path,
    changed_files: Option<&BTreeSet<&str>>,
) -> Vec<Finding> {
    if !root.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    if !root.join("Cargo.lock").is_file()
        && !root.join("deslopfy.toml").is_file()
        && !root.join("deslopfy-baseline.toml").is_file()
    {
        return Vec::new();
    }
    if !binary_exists_on_path("cargo-deslopfy") {
        return Vec::new();
    }
    let mut args = vec!["deslopfy", "--format", "json"];
    if changed_files.is_some()
        && run_command_bounded("git", &["rev-parse", "--verify", "HEAD"], root, 2_000)
            .is_ok_and(|o| o.exit_code == Some(0))
    {
        args.extend(["--changed-since", "HEAD"]);
    }
    let outcome = run_command_bounded("cargo-deslopfy", &args, root, DESLOPFY_TIMEOUT_MS);
    let Ok(out) = outcome else {
        return Vec::new();
    };
    if out.timed_out || out.stdout.trim().is_empty() {
        return Vec::new();
    }
    parse_deslopfy_json(root, &out.stdout)
}

/// Parses `cargo deslopfy --format json` stdout into `deslop` `Finding` entries,
/// covering `findings`, `stale_baseline`, `disabled_core`, and file-level analysis errors.
#[must_use]
pub(crate) fn parse_deslopfy_json(root: &Path, stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    if let Some(items) = extract_items_array(&val, &["findings", "diagnostics", "issues"]) {
        out.extend(items.iter().filter_map(|i| parse_deslopfy_item(root, i)));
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
    let raw_file = first_str(obj, &["file", "path", "file_path"])
        .or_else(|| nested_str(obj, "location", &["file", "path"]))
        .or_else(|| nested_str(obj, "span", &["file", "path"]))
        .unwrap_or(".");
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
    let why = first_str(obj, &["why", "rationale", "category"])
        .unwrap_or(
            "Detected by cargo-deslopfy deterministic Rust AI-slop and bug-pattern analysis.",
        )
        .to_string();
    let fix = first_str(obj, &["fix", "help", "suggestion", "remediation"])
        .unwrap_or("Address the cargo-deslopfy finding or configure deslopfy.toml.")
        .to_string();
    let snippet = first_str(obj, &["snippet", "code_snippet", "source"])
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .to_string();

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deslopfy_findings_stale_baseline_and_disabled_core() {
        let json = r#"{
            "findings": [
                {
                    "rule": "swallowed-error",
                    "file": "src/lib.rs",
                    "line": 42,
                    "severity": "error",
                    "message": "Error discarded in match arm",
                    "help": "Propagate the error with ?"
                }
            ],
            "stale_baseline": [
                { "path": "src/old.rs", "rule": "redundant-clone", "baseline": 4, "now": 1 }
            ],
            "disabled_core": [
                { "rule": "unresolved-glob", "reason": "generated prelude bindings" }
            ],
            "files": [
                { "path": "src/broken.rs", "error": "unexpected token" }
            ]
        }"#;
        let parsed = parse_deslopfy_json(Path::new("/repo"), json);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].rule_id, "DESLOPFY_SWALLOWED_ERROR");
        assert_eq!(parsed[1].rule_id, "DESLOPFY_STALE_BASELINE");
        assert_eq!(parsed[1].file, "src/old.rs");
        assert!(parsed[1].what.contains("baseline 4 -> now 1"));
        assert!(parsed[1].fix.contains("cargo deslopfy baseline"));
        assert_eq!(parsed[2].rule_id, "DESLOPFY_DISABLED_CORE");
        assert!(parsed[2].what.contains("generated prelude bindings"));
        assert_eq!(parsed[3].rule_id, "DESLOPFY_FILE_ERROR");
        assert_eq!(parsed[3].file, "src/broken.rs");
    }

    #[test]
    fn rust_manifest_change_filter_skips_source_only_edits() {
        let src_only: BTreeSet<&str> = ["crates/sys/src/exec.rs", "README.md"]
            .into_iter()
            .collect();
        assert!(!has_rust_manifest_changes(&src_only));

        let with_deny: BTreeSet<&str> = ["crates/sys/src/exec.rs", "deny.toml"]
            .into_iter()
            .collect();
        assert!(has_rust_manifest_changes(&with_deny));

        let with_lock: BTreeSet<&str> = ["Cargo.lock"].into_iter().collect();
        assert!(has_rust_manifest_changes(&with_lock));
    }

    #[test]
    fn filter_and_dedup_findings_applies_all_gates_and_deduplicates() {
        let make = |rule_id: &str, file: &str, line: usize, lang: Lang| Finding {
            rule_id: rule_id.to_string(),
            lang,
            layer: Layer::StaticD0,
            severity: Severity::Warning,
            file: file.to_string(),
            line,
            what: "sample finding".to_string(),
            why: "sample reason".to_string(),
            fix: "sample fix".to_string(),
            snippet: String::new(),
        };
        let input = vec![
            make("KEEP_ME", "src/a.rs", 10, Lang::Rust),
            make("KEEP_ME", "src/a.rs", 10, Lang::Rust),
            make("DISABLED_ONE", "src/a.rs", 12, Lang::Rust),
            make("KEEP_ME", "vendor/gen.rs", 1, Lang::Rust),
            make("KEEP_ME", "src/b.ts", 2, Lang::TypeScript),
            make("KEEP_ME", ".", 1, Lang::Rust),
        ];
        let disabled: BTreeSet<&str> = ["DISABLED_ONE"].into_iter().collect();
        let excludes = vec!["vendor".to_string()];
        let changed: BTreeSet<&str> = ["src/a.rs"].into_iter().collect();
        let out = filter_and_dedup_findings(
            input,
            &disabled,
            &excludes,
            Some(Lang::Rust),
            Some(&changed),
        );
        let keys: Vec<(&str, &str, usize)> = out
            .iter()
            .map(|f| (f.rule_id.as_str(), f.file.as_str(), f.line))
            .collect();
        assert_eq!(keys, vec![("KEEP_ME", "src/a.rs", 10), ("KEEP_ME", ".", 1)]);
    }
}
