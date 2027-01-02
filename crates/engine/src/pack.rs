//! Trait interface implemented by every `lang-*` language or cross-wire pack.

use unsloppy_sys::Tone;

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::{
    CodeAssumptions, Finding, Lang, Phase, RepoConfig, RuleProbe, RuleSpec, Status, StepResult,
};

/// Scope filter controlling whether all workspace files or only uncommitted changes are scanned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanScope {
    /// Scan all tracked/unignored files in the repository.
    FullRepo,
    /// Scan only modified and untracked files from `git status --porcelain`.
    ChangedOnly,
}

/// Controls whether external companion tools run on cache misses during `run_check`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CompanionMode {
    /// Run all eligible companions (serving cache hits and spawning misses).
    #[default]
    Full,
    /// Serve already-cached companion findings from Turso without spawning uncached subprocesses.
    CachedOnly,
    /// Skip all external companion tools completely.
    Skip,
}

/// Controls whether findings are restricted to uncommitted git diff hunks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HunkFilter {
    /// Report findings on all scanned lines.
    #[default]
    AllLines,
    /// Keep only findings on lines added or modified in the uncommitted git diff (plus untracked files).
    ChangedHunksOnly,
}

/// Context passed into static D0 scanning hooks.
#[derive(Debug, Clone)]
pub struct ScanContext<'a> {
    /// Repository root directory.
    pub root: &'a Path,
    /// Discovered files (already filtered when `--changed` is used).
    pub files: &'a [ScannedFile],
    /// Loaded `unsloppy.toml` settings.
    pub config: &'a RepoConfig,
}

/// Single-pass D0 output of one pack: findings plus production escape-hatch counts gathered from the same scan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackScan {
    /// Static findings emitted by the pack's D0 rules.
    pub findings: Vec<Finding>,
    /// `#[allow]`, `unsafe`, FFI, and inline-asm counts from production code.
    pub assumptions: CodeAssumptions,
}

/// Execution mode for `unsloppy gate --fail-fast`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailFastMode {
    /// Run all non-skipped steps to collect a complete picture.
    RunAll,
    /// Stop executing build steps after the first failing step.
    StopOnFailure,
}

/// Context passed into build/D1 (and target-triggered D2) gate steps.
#[derive(Debug, Clone)]
pub struct GateContext<'a> {
    /// Repository root directory.
    pub root: &'a Path,
    /// Active gate lifecycle phase (D1 steps run on `PostBuild`/`PrePr`; D2 formal checks run on `PrePr`).
    pub phase: Phase,
    /// Step names skipped explicitly by the user.
    pub skip_steps: &'a [String],
    /// Whether to abort remaining steps after a failure.
    pub fail_fast: FailFastMode,
    /// Loaded `unsloppy.toml` settings.
    pub config: &'a RepoConfig,
}

/// Severity classification of a `deslop doctor` diagnostic probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeLevel {
    /// Everything required for this tool or setting is healthy.
    Healthy,
    /// Optional tool is missing or outdated (causes degraded gates, not broken builds).
    Degraded,
    /// Binary exists on PATH, but fails to execute cleanly (e.g. broken shared library link).
    Broken,
    /// Required tool missing or environment conflict (must fix before building).
    Blocking,
}

/// Single diagnostic check item reported by `deslop doctor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorCheck {
    /// Short identifier (e.g. `rustc`, `clippy`, `rustc_wrapper`).
    pub name: String,
    /// Health level.
    pub level: ProbeLevel,
    /// Observed version or diagnostic status.
    pub observation: String,
    /// Exact action the user should take if not `Healthy`.
    pub action: String,
}

/// Planned or applied filesystem change from `deslop init`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InitAction {
    /// Relative path inside the target repository.
    pub rel_path: String,
    /// What this file enforces.
    pub purpose: String,
    /// Planned disposition (`create`, `keep`, `update`).
    pub disposition: String,
    /// Desired file contents (if `create` or `update`).
    pub content: String,
    /// Whether executable permission bit (`0o755`) should be set on Unix.
    pub executable: InitExecutable,
}

/// File permission mode for generated hook scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InitExecutable {
    /// Regular non-executable config file (`0o644`).
    Regular,
    /// Executable hook script (`0o755`).
    Script,
}

/// Unified interface implemented by `unsloppy-lang-rust`, `unsloppy-lang-go`, `unsloppy-lang-ts`, and `unsloppy-lang-wire`.
pub trait LanguagePack: Send + Sync {
    /// Language family owned by this pack.
    fn lang(&self) -> Lang;

    /// Canonical rule specifications with self-explanatory summaries, reasons, and fixes.
    fn rules(&self) -> &'static [RuleSpec];

    /// Planted broken/clean probes covering every rule in `rules()`; drives `able_to_fail` tests and `unsloppy selftest`.
    fn rule_probes(&self) -> &'static [RuleProbe];

    /// Returns true if `root` contains projects belonging to this pack.
    fn detect(&self, root: &Path) -> bool;

    /// Runs fast deterministic D0 static checks in one pass, returning findings and production escape-hatch counts together.
    fn scan_static(&self, ctx: &ScanContext<'_>) -> PackScan;

    /// Returns `true` when this pack supports sound per-file D0 caching in `file_scan_cache`.
    fn supports_per_file_cache(&self) -> bool {
        false
    }

    /// Returns `true` when `file` participates in this pack's per-file D0 cache bucket.
    fn matches_cacheable_file(&self, file: &ScannedFile) -> bool {
        file.lang == self.lang()
    }

    /// Optional workspace-level topology/config salt mixed into per-file cache fingerprints.
    fn extra_cache_salt(&self, _ctx: &ScanContext<'_>) -> String {
        String::new()
    }

    /// Scans only the files at `target_indices` inside `ctx.files`, returning one `(rel_path, PackScan)`
    /// entry per scanned file while keeping full `ctx.files` available for read-only topology lookups.
    fn scan_static_subset(
        &self,
        ctx: &ScanContext<'_>,
        target_indices: &[usize],
    ) -> Vec<(String, PackScan)> {
        select_pack_files(ctx.files, target_indices)
            .into_iter()
            .map(|file| {
                let single_ctx = ScanContext {
                    root: ctx.root,
                    files: std::slice::from_ref(file),
                    config: ctx.config,
                };
                (file.rel_path.clone(), self.scan_static(&single_ctx))
            })
            .collect()
    }

    /// Variant of [`Self::scan_static_subset`] receiving the `extra_cache_salt` already computed
    /// for this scan pass so packs can reuse precomputed workspace topology without re-reading files.
    fn scan_static_subset_with_salt(
        &self,
        ctx: &ScanContext<'_>,
        target_indices: &[usize],
        _salt: &str,
    ) -> Vec<(String, PackScan)> {
        self.scan_static_subset(ctx, target_indices)
    }

    /// Discovers lockfile hashes and compiler toolchain versions for receipt attribution.
    fn collect_provenance(
        &self,
        _root: &Path,
    ) -> (BTreeMap<String, String>, BTreeMap<String, String>) {
        (BTreeMap::new(), BTreeMap::new())
    }

    /// Executes D1 compiler, linter, test, and dependency steps.
    fn run_build_steps(&self, ctx: &GateContext<'_>) -> Vec<StepResult>;

    /// Probes installed tools and config conflicts for `deslop doctor`.
    fn doctor_probes(&self, root: &Path) -> Vec<DoctorCheck>;

    /// Proposes or writes starter configs and git hooks for `deslop init`.
    fn init_actions(&self, root: &Path) -> Vec<InitAction>;
}

/// Helper converting exit code / timeout output into a uniform `StepResult`.
#[must_use]
pub fn missing_tool_step(name: &str, install_hint: &str) -> StepResult {
    StepResult {
        name: name.to_string(),
        layer: unsloppy_schema::types::Layer::BuildD1,
        status: Status::Degraded,
        duration_ms: 0,
        summary: format!("Optional tool unavailable; step marked degraded ({install_hint})."),
        details: vec![format!("Install: {install_hint}")],
        test_counts: None,
    }
}

/// Rewrites `cargo install ...` commands inside an install hint to include `--force` without duplicating it.
#[must_use]
pub fn with_cargo_install_force(hint: &str) -> String {
    let mut out = String::with_capacity(hint.len() + 8);
    let mut rest = hint;
    while let Some(idx) = rest.find("cargo install ") {
        let (before, after_start) = rest.split_at(idx);
        out.push_str(before);
        let clause_end = ["&&", ";", " or ", ")", "`"]
            .iter()
            .filter_map(|delim| after_start.find(delim))
            .min()
            .unwrap_or(after_start.len());
        let (clause, tail) = after_start.split_at(clause_end);
        let trimmed = clause.trim_end();
        out.push_str(trimmed);
        if !trimmed
            .split_whitespace()
            .any(|tok| tok == "--force" || tok == "-f")
        {
            out.push_str(" --force");
        }
        let trailing_ws = &clause[trimmed.len()..];
        out.push_str(trailing_ws);
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// Builds a standardized [`DoctorCheck`] for a binary found on `PATH` that failed to execute.
#[must_use]
pub fn broken_doctor_check(
    name: &str,
    path: &Path,
    exit_code: Option<i32>,
    reason: &str,
    install_hint: &str,
) -> DoctorCheck {
    let exit_label = exit_code.map_or_else(|| "terminated".to_string(), |c| format!("exit {c}"));
    let forced_hint = with_cargo_install_force(install_hint);
    DoctorCheck {
        name: name.to_string(),
        level: ProbeLevel::Broken,
        observation: format!("{} ({exit_label}): {reason}", path.display()),
        action: format!(
            "Binary exists at `{}` but failed to run ({exit_label}); reinstall or repair with `{forced_hint}`.",
            path.display()
        ),
    }
}

/// Renders `deslop doctor` diagnostic probes into human-readable terminal text.
#[must_use]
pub fn render_doctor_human(checks: &[DoctorCheck]) -> String {
    let style = unsloppy_sys::Style::stdout();
    let mut out = style.section("Environment Doctor");
    let mut ok_count = 0usize;
    let mut opt_count = 0usize;
    let mut broken_count = 0usize;
    let mut blk_count = 0usize;
    for c in checks {
        let badge = match c.level {
            ProbeLevel::Healthy => {
                ok_count += 1;
                style.paint(Tone::GreenBold, "[OK      ]")
            }
            ProbeLevel::Degraded => {
                opt_count += 1;
                style.paint(Tone::YellowBold, "[OPTIONAL]")
            }
            ProbeLevel::Broken => {
                broken_count += 1;
                style.paint(Tone::RedBold, "[BROKEN  ]")
            }
            ProbeLevel::Blocking => {
                blk_count += 1;
                style.paint(Tone::RedBold, "[BLOCKING]")
            }
        };
        out.push_str(&format!(
            "  {badge} {:<16} {}\n",
            style.paint(Tone::Bold, &c.name),
            style.paint(Tone::Dim, &c.observation)
        ));
        if !c.action.is_empty() {
            out.push_str(&format!(
                "             {} {}\n",
                style.paint(Tone::CyanBold, "Fix:"),
                c.action
            ));
        }
    }
    let broken_part = if broken_count > 0 {
        format!(
            ", {} broken",
            style.paint(Tone::RedBold, &broken_count.to_string())
        )
    } else {
        String::new()
    };
    out.push_str(&format!(
        "\n{} {} ok, {} optional{broken_part}, {} blocking\n",
        style.paint(Tone::Bold, "Summary:"),
        style.paint(Tone::Green, &ok_count.to_string()),
        style.paint(Tone::Yellow, &opt_count.to_string()),
        if blk_count > 0 {
            style.paint(Tone::RedBold, &blk_count.to_string())
        } else {
            style.paint(Tone::Dim, "0")
        }
    ));
    out
}

/// Selects files at `target_indices` from `files` while skipping out-of-bounds indices.
#[must_use]
pub fn select_pack_files<'a>(
    files: &'a [ScannedFile],
    target_indices: &[usize],
) -> Vec<&'a ScannedFile> {
    target_indices
        .iter()
        .filter_map(|&idx| files.get(idx))
        .collect()
}

pub use unsloppy_schema::config::{merge_code_assumptions, rust_feature_cli_args};

/// Merges two [`PackScan`] results by appending findings and summing assumptions.
#[must_use]
pub fn merge_pack_scans(mut acc: PackScan, item: PackScan) -> PackScan {
    acc.findings.extend(item.findings);
    merge_code_assumptions(&mut acc.assumptions, item.assumptions);
    acc
}

/// Returns `true` when any doctor check has blocking severity.
#[must_use]
pub fn checks_have_blocker(checks: &[DoctorCheck]) -> bool {
    checks.iter().any(|c| c.level == ProbeLevel::Blocking)
}

/// Serializes `deslop doctor` diagnostic probes into a typed JSON object.
#[must_use]
pub fn doctor_checks_to_json(checks: &[DoctorCheck]) -> Value {
    let has_blocking = checks_have_blocker(checks);
    let items: Vec<Value> = checks
        .iter()
        .map(|c| {
            let lvl = match c.level {
                ProbeLevel::Healthy => "healthy",
                ProbeLevel::Degraded => "degraded",
                ProbeLevel::Broken => "broken",
                ProbeLevel::Blocking => "blocking",
            };
            json!({
                "name": c.name,
                "level": lvl,
                "observation": c.observation,
                "action": c.action,
            })
        })
        .collect();
    json!({
        "blocking": has_blocking,
        "checks": items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_doctor_check_renders_broken_badge_and_appends_force_once() {
        assert_eq!(
            with_cargo_install_force("cargo install cargo-geiger --locked"),
            "cargo install cargo-geiger --locked --force"
        );
        assert_eq!(
            with_cargo_install_force("cargo install deslopfy --locked --force"),
            "cargo install deslopfy --locked --force"
        );
        assert_eq!(
            with_cargo_install_force(
                "cargo install cargo-llvm-cov --locked && rustup component add llvm-tools-preview"
            ),
            "cargo install cargo-llvm-cov --locked --force && rustup component add llvm-tools-preview"
        );

        let check = broken_doctor_check(
            "cargo-geiger",
            Path::new("/usr/local/bin/cargo-geiger"),
            Some(134),
            "dyld: Library not loaded: libgit2.1.9.dylib",
            "cargo install cargo-geiger --locked",
        );
        assert_eq!(check.level, ProbeLevel::Broken);
        assert!(check.observation.contains("exit 134"));
        assert!(
            check
                .action
                .contains("cargo install cargo-geiger --locked --force")
        );

        unsloppy_sys::set_color_choice(unsloppy_sys::ColorChoice::Never);
        let rendered = render_doctor_human(std::slice::from_ref(&check));
        assert!(rendered.contains("[BROKEN  ]"), "rendered:\n{rendered}");
        assert!(rendered.contains("1 broken"), "rendered:\n{rendered}");
        assert!(!rendered.contains("not installed"));

        let json = doctor_checks_to_json(&[check]);
        assert_eq!(json["checks"][0]["level"], "broken");
    }
}
