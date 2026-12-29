//! Language-agnostic D0 rules: secrets, file size, inline waivers, atomic writes, cryptic error copy, custom project rules, and crate DAG.

mod catalog;
mod limits;
mod predicates;
pub use catalog::CORE_RULES;
pub use predicates::{extract_reason_attr, parse_inline_waiver_comment};

use std::collections::BTreeSet;
use std::path::Path;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use unsloppy_policy::waiver::InlineWaiver;
use unsloppy_schema::types::{CustomRule, FileScope, Finding, Lang, Layer, RepoConfig, Severity};

use self::predicates::{
    TrivialWaiverPolicy, eval_inline_waiver, find_hardcoded_local_path, has_cryptic_error_literal,
    has_hardcoded_secret, has_non_atomic_secret_write, may_contain_direct_write,
    may_contain_error_call, may_contain_local_path, may_contain_secret,
};
use crate::alloc_util::{BumpVec, collect_lines_in_bump, with_scan_arena};
use crate::dag::check_workspace_dag;
use crate::walker::{ScannedFile, read_file_text};
use crate::workspace_roots::path_glob_matches;

/// Output of scanning a workspace or single file with language-agnostic rules.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CoreScanOutput {
    /// Active raw core findings (before applying valid waivers).
    pub findings: Vec<Finding>,
    /// Valid inline `unsloppy:allow` waivers discovered in files.
    pub inline_waivers: Vec<InlineWaiver>,
}

/// Filters `files` to the exact subset eligible for per-file language-agnostic core scanning.
#[must_use]
pub fn core_target_files<'a>(
    files: &'a [ScannedFile],
    lang_filter: Option<Lang>,
    custom_rules: &[CustomRule],
) -> Vec<&'a ScannedFile> {
    files
        .iter()
        .filter(|f| should_scan_core_file(f, lang_filter, custom_rules))
        .collect()
}

/// Scans `targets` per file (in parallel via `rayon` when `targets.len() >= 8`), returning one
/// [`CoreScanOutput`] per input file in matching order.
#[must_use]
pub fn scan_core_per_file(targets: &[&ScannedFile], config: &RepoConfig) -> Vec<CoreScanOutput> {
    let disabled: BTreeSet<&str> = config.disabled_rules.iter().map(String::as_str).collect();
    if targets.len() >= 8 {
        targets
            .par_iter()
            .map(|file| scan_single_core_file(file, &disabled, config))
            .collect()
    } else {
        targets
            .iter()
            .map(|file| scan_single_core_file(file, &disabled, config))
            .collect()
    }
}

/// Runs repository-level topology rules (`CORE_WIDE_DIRECTORY` and `CORE_BOUNDARY_DAG`).
#[must_use]
pub fn scan_core_repo_level(
    root: &Path,
    files: &[ScannedFile],
    config: &RepoConfig,
    lang_filter: Option<Lang>,
) -> Vec<Finding> {
    let disabled: BTreeSet<&str> = config.disabled_rules.iter().map(String::as_str).collect();
    let mut findings = Vec::new();
    if !disabled.contains("CORE_WIDE_DIRECTORY") {
        limits::scan_wide_directories(files, config.max_dir_files, lang_filter, &mut findings);
    }

    if !disabled.contains("CORE_BOUNDARY_DAG")
        && matches!(lang_filter, None | Some(Lang::Agnostic | Lang::Rust))
    {
        findings.extend(check_workspace_dag(
            root,
            &config.layer_order,
            &config.crate_order,
        ));
    }
    findings
}

/// Scans discovered files for language-agnostic issues and inline waivers, plus workspace DAG boundaries.
#[must_use]
pub fn scan_core(root: &Path, files: &[ScannedFile], config: &RepoConfig) -> CoreScanOutput {
    scan_core_filtered(root, files, config, None)
}

/// Scans discovered files matching `lang_filter` for core D0 rules, inline waivers, and custom project rules.
#[must_use]
pub fn scan_core_filtered(
    root: &Path,
    files: &[ScannedFile],
    config: &RepoConfig,
    lang_filter: Option<Lang>,
) -> CoreScanOutput {
    let targets = core_target_files(files, lang_filter, &config.custom_rules);
    let mut out = CoreScanOutput::default();
    for mut item in scan_core_per_file(&targets, config) {
        out.findings.append(&mut item.findings);
        out.inline_waivers.append(&mut item.inline_waivers);
    }
    out.findings
        .extend(scan_core_repo_level(root, files, config, lang_filter));
    out
}

fn should_scan_core_file(
    file: &ScannedFile,
    lang_filter: Option<Lang>,
    custom_rules: &[CustomRule],
) -> bool {
    let matches_filter = match lang_filter {
        None | Some(Lang::Agnostic) => true,
        Some(Lang::CrossWire) => matches!(file.lang, Lang::Rust | Lang::Go | Lang::TypeScript),
        Some(target) => file.lang == target,
    };
    if !matches_filter {
        return false;
    }
    if file.lang != Lang::Agnostic || file.is_manifest {
        return true;
    }
    is_scannable_agnostic_file(&file.rel_path)
        || custom_rules
            .iter()
            .any(|r| custom_rule_applies_to_file(r, file))
}

fn is_scannable_agnostic_file(rel: &str) -> bool {
    let name = rel.rsplit_once('/').map_or(rel, |(_, n)| n);
    if matches!(
        name,
        "Cargo.lock"
            | "go.sum"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "yarn.lock"
            | "bun.lock"
            | "bun.lockb"
            | "Dockerfile"
            | "Makefile"
    ) {
        return name == "Dockerfile" || name == "Makefile";
    }
    if name == ".env" || name.starts_with(".env.") {
        return true;
    }
    if crate::ui_rules::is_ui_asset_path(rel) {
        return true;
    }
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(
        ext,
        "yml"
            | "yaml"
            | "toml"
            | "json"
            | "sh"
            | "bash"
            | "zsh"
            | "py"
            | "js"
            | "mjs"
            | "cjs"
            | "jsx"
            | "sql"
    )
}

fn custom_rule_applies_to_file(rule: &CustomRule, file: &ScannedFile) -> bool {
    if file.scope != FileScope::Production || file.is_manifest {
        return false;
    }
    if let Some(target_lang) = rule.lang
        && file.lang != target_lang
    {
        return false;
    }
    if let Some(ref glob) = rule.glob
        && !path_glob_matches(glob, &file.rel_path)
    {
        return false;
    }
    !rule
        .exclude_globs
        .iter()
        .any(|ex| path_glob_matches(ex, &file.rel_path))
}

fn scan_single_core_file(
    file: &ScannedFile,
    disabled: &BTreeSet<&str>,
    config: &RepoConfig,
) -> CoreScanOutput {
    let mut out = CoreScanOutput::default();
    let Some(content) = read_file_text(file) else {
        return out;
    };

    let max_lines = config.max_lines_for(file.lang);
    let max_fn_lines = config.max_fn_lines_for(file.lang);
    let check_large_file = !disabled.contains("CORE_LARGE_FILE")
        && file.scope == FileScope::Production
        && !file.is_manifest
        && file.lang != Lang::Agnostic;
    let check_long_fn = !disabled.contains("CORE_FUNCTION_TOO_LONG")
        && file.scope == FileScope::Production
        && !file.is_manifest
        && file.lang != Lang::Agnostic;

    let (line_count, is_generated) = with_scan_arena(|bump| {
        let mut active_custom = BumpVec::new_in(bump);
        for rule in &config.custom_rules {
            if !disabled.contains(rule.id.as_str()) && custom_rule_applies_to_file(rule, file) {
                active_custom.push(rule);
            }
        }
        let lines = collect_lines_in_bump(content, bump);
        let line_count = scan_file_lines(file, content, &lines, disabled, &active_custom, &mut out);
        if check_long_fn {
            limits::scan_long_functions(file, &lines, max_fn_lines, &mut out.findings);
        }
        let is_generated = check_large_file
            && line_count > max_lines
            && is_generated_artifact(&file.rel_path, &lines);
        (line_count, is_generated)
    });

    if crate::gha::is_gha_workflow_path(&file.rel_path) {
        crate::gha::scan_gha_workflow(file, content, disabled, &mut out.findings);
    }
    crate::twelve_factor::scan_twelve_factor_file(file, content, disabled, &mut out.findings);
    crate::ui_rules::scan_ui_and_copy_file(file, content, disabled, &mut out.findings);

    if check_large_file && !is_generated && line_count > max_lines {
        out.findings.push(core_finding(
            "CORE_LARGE_FILE",
            Severity::Warning,
            file,
            1,
            format!(
                "File '{}' has {} lines, exceeding the {} line limit.",
                file.rel_path, line_count, max_lines
            ),
            "Oversized files mix unrelated logic and slow both human comprehension and agent edits.",
            "Extract cohesive submodules so each file focuses on one clear responsibility.",
            &format!("total lines: {line_count}"),
        ));
    }

    out
}

fn scan_file_lines(
    file: &ScannedFile,
    content: &str,
    lines: &[&str],
    disabled: &BTreeSet<&str>,
    active_custom: &[&CustomRule],
    out: &mut CoreScanOutput,
) -> usize {
    let check_waivers = content.contains(":allow");
    let check_secret = !disabled.contains("CORE_HARDCODED_SECRET")
        && file.scope != FileScope::Test
        && may_contain_secret(content);
    let check_local_path = !disabled.contains("CORE_HARDCODED_LOCAL_PATH")
        && file.scope != FileScope::Test
        && may_contain_local_path(content);
    let check_write = !disabled.contains("CORE_NON_ATOMIC_SECRET_WRITE")
        && file.scope.is_production_code()
        && may_contain_direct_write(content);
    let check_cryptic = !disabled.contains("CORE_CRYPTIC_ERROR_COPY")
        && file.scope == FileScope::Production
        && may_contain_error_call(content);

    if !check_waivers
        && !check_secret
        && !check_local_path
        && !check_write
        && !check_cryptic
        && active_custom.is_empty()
        && (file.lang != Lang::Rust || !content.contains("#[cfg("))
    {
        return lines.len();
    }

    let mut in_test_mod = false;
    let mut test_brace_depth = 0isize;
    let mut prod_line_count = 0usize;
    let waiver_policy = if disabled.contains("CORE_TRIVIAL_WAIVER") {
        TrivialWaiverPolicy::Ignore
    } else {
        TrivialWaiverPolicy::EmitFinding
    };

    for (idx, raw_line) in lines.iter().copied().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();

        if check_waivers
            && (trimmed.contains("unsloppy:allow ") || trimmed.contains("unsloppy:allow-file "))
            && let Some(outcome) =
                eval_inline_waiver(trimmed, &file.rel_path, file.lang, line_no, waiver_policy)
        {
            match outcome {
                Ok(w) => out.inline_waivers.push(w),
                Err(f) => out.findings.push(f),
            }
        }

        if file.lang == Lang::Rust {
            if trimmed.starts_with("#[cfg(test)]") || trimmed.starts_with("#[cfg(all(test") {
                in_test_mod = true;
                test_brace_depth = 0;
            }
            if in_test_mod {
                test_brace_depth += count_byte(trimmed, b'{') - count_byte(trimmed, b'}');
                if (test_brace_depth <= 0 && trimmed.contains('}'))
                    || (test_brace_depth == 0 && trimmed.ends_with(';'))
                {
                    in_test_mod = false;
                }
                continue;
            }
        }
        prod_line_count += 1;

        if trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }

        if check_secret && has_hardcoded_secret(trimmed) {
            out.findings.push(core_finding(
                "CORE_HARDCODED_SECRET",
                Severity::Error,
                file,
                line_no,
                "Suspected hardcoded API secret or private key literal found in source code."
                    .to_string(),
                "Credentials checked into source control expose accounts and require immediate key revocation.",
                "Load the secret at runtime from an environment variable or secret manager.",
                "[redacted secret candidate]",
            ));
        }

        if check_local_path && let Some(leaked) = find_hardcoded_local_path(trimmed) {
            out.findings.push(core_finding(
                "CORE_HARDCODED_LOCAL_PATH",
                Severity::Warning,
                file,
                line_no,
                format!(
                    "Hardcoded local user directory path `{leaked}` breaks portability across machines."
                ),
                "Machine-specific `/Users/<name>/`, `/home/<name>/`, or `C:\\Users\\<name>\\` paths fail on other developer machines and CI and leak local usernames.",
                "Derive the directory from `$HOME`/`%USERPROFILE%`, `dirs`/`os.homedir()`, or a workspace-relative path.",
                trimmed,
            ));
        }

        if check_write && has_non_atomic_secret_write(trimmed) {
            out.findings.push(core_finding(
                "CORE_NON_ATOMIC_SECRET_WRITE",
                Severity::Error,
                file,
                line_no,
                "Direct non-atomic write detected on a secret, token, or config path.".to_string(),
                "Truncating and writing directly leaves empty or half-written credentials if the process crashes.",
                "Write to a temporary file in the same directory, sync it, and rename atomically into place.",
                trimmed,
            ));
        }

        if check_cryptic && has_cryptic_error_literal(trimmed) {
            out.findings.push(core_finding(
                "CORE_CRYPTIC_ERROR_COPY",
                Severity::Warning,
                file,
                line_no,
                "Error message uses a generic placeholder like \"error\" or \"failed\" with no actionable context."
                    .to_string(),
                "Self-explanatory errors let users fix problems immediately instead of hunting through source code.",
                "Include what operation failed, which input caused it, and what step fixes it.",
                trimmed,
            ));
        }

        for rule in active_custom {
            if rule
                .forbid_patterns
                .iter()
                .any(|pat| trimmed.contains(pat.as_str()))
            {
                out.findings.push(core_finding(
                    &rule.id,
                    rule.severity,
                    file,
                    line_no,
                    rule.summary.clone(),
                    &rule.why,
                    &rule.fix,
                    trimmed,
                ));
            }
        }
    }

    prod_line_count
}

#[expect(
    clippy::too_many_arguments,
    reason = "Shared internal constructor avoids repeating Finding struct literals across core rules"
)]
fn core_finding(
    rule_id: &str,
    severity: Severity,
    file: &ScannedFile,
    line: usize,
    what: String,
    why: &str,
    fix: &str,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang: file.lang,
        layer: Layer::StaticD0,
        severity,
        file: file.rel_path.clone(),
        line,
        what,
        why: why.to_string(),
        fix: fix.to_string(),
        snippet: snippet.to_string(),
    }
}

fn count_byte(line: &str, needle: u8) -> isize {
    isize::try_from(line.bytes().filter(|&b| b == needle).count()).unwrap_or(0)
}

/// Returns `true` for machine-generated files (completion specs or explicit generator headers)
/// that should not trigger `CORE_LARGE_FILE` manual-splitting warnings.
fn is_generated_artifact(rel_path: &str, lines: &[&str]) -> bool {
    if rel_path.starts_with("completions/")
        || rel_path.contains("/completions/")
        || rel_path.ends_with(".generated.ts")
        || rel_path.ends_with(".generated.rs")
        || rel_path.ends_with(".pb.go")
        || rel_path.ends_with(".pb.rs")
    {
        return true;
    }
    lines.iter().take(6).any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("auto-generated")
            || lower.contains("autogenerated")
            || lower.contains("@generated")
            || lower.contains("do not edit")
            || lower.contains("code generated by")
    })
}
