//! Companion execution scopes, path filters, and `cargo-deslopfy` collector.

use std::collections::BTreeSet;
use std::path::Path;

use unsloppy_schema::types::{Finding, Lang};
use unsloppy_sys::{binary_exists_on_path, run_command_bounded};

use crate::companion_util::{probe_cli_capabilities, run_nonempty_stdout};
use crate::companions::deslopfy_parse::parse_deslopfy_json;
use crate::scheduler::FileGlobFilter;

/// Whether the active `--changed` scope includes newly created untracked files absent from `git diff HEAD`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UntrackedScope {
    TrackedOnly,
    IncludesUntracked,
}

/// Known `HEAD` availability from the shared single-pass [`unsloppy_scan::git_snapshot::GitSnapshot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GitHeadState {
    Present,
    Absent,
    Unknown,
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

pub(crate) fn filter_and_dedup_findings(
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

pub(crate) fn rust_eco_glob_filter() -> FileGlobFilter {
    FileGlobFilter::for_globs([
        "Cargo.toml",
        "**/Cargo.toml",
        "Cargo.lock",
        "**/Cargo.lock",
        "deny.toml",
        "**/deny.toml",
    ])
}

pub(crate) fn deslop_please_glob_filter() -> FileGlobFilter {
    FileGlobFilter {
        langs: vec![Lang::Rust, Lang::Go, Lang::TypeScript],
        globs: vec![
            "**/*.mjs".to_string(),
            "**/*.cjs".to_string(),
            "**/*.py".to_string(),
            "**/*.swift".to_string(),
            "**/*.java".to_string(),
            "**/*.kt".to_string(),
            "**/*.kts".to_string(),
            "**/*.c".to_string(),
            "**/*.cc".to_string(),
            "**/*.cpp".to_string(),
            "**/*.h".to_string(),
            "**/*.hpp".to_string(),
            "**/*.hxx".to_string(),
            "**/*.hh".to_string(),
            "**/pyproject.toml".to_string(),
            "**/Package.swift".to_string(),
            "**/pom.xml".to_string(),
            "**/build.gradle".to_string(),
            "**/build.gradle.kts".to_string(),
            "**/CMakeLists.txt".to_string(),
            "**/meson.build".to_string(),
            "**/.deslop-please.allow".to_string(),
        ],
    }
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
    untracked_scope: UntrackedScope,
    git_head: GitHeadState,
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
    let caps = probe_cli_capabilities("cargo-deslopfy", &["deslopfy", "--help"], None, root);
    if caps.advertised_flag("--format") == Some(false) {
        return Vec::new();
    }
    let mut args = vec!["deslopfy", "--format", "json"];
    let has_head = match git_head {
        GitHeadState::Present => true,
        GitHeadState::Absent => false,
        GitHeadState::Unknown => {
            run_command_bounded("git", &["rev-parse", "--verify", "HEAD"], root, 2_000)
                .is_ok_and(|o| o.exit_code == Some(0))
        }
    };
    if changed_files.is_some()
        && untracked_scope == UntrackedScope::TrackedOnly
        && caps.supports_flag("--changed-since")
        && has_head
    {
        args.extend(["--changed-since", "HEAD"]);
    }
    let Some(stdout) = run_nonempty_stdout("cargo-deslopfy", &args, root, DESLOPFY_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    parse_deslopfy_json(root, &stdout)
}
