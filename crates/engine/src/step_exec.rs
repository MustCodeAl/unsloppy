//! Shared bounded subprocess step execution, compiler-error extraction, and multi-root `--skip` matching for `unsloppy gate`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};

use unsloppy_policy::ratchet::{evaluate_ratchet, parse_baseline_json};
use unsloppy_schema::config::{env_var, resolve_state_file};
use unsloppy_schema::types::{Lang, Layer, Status, StepResult};
use unsloppy_sys::{CommandOutput, probe_tool, run_command_bounded_env};

use crate::pack::InitAction;

/// Default timeout applied to individual build/lint/test gate steps (10 minutes).
pub const GATE_STEP_TIMEOUT_MS: u64 = 600_000;

static GATE_SCOPE_LOCK: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
static GATE_TIMEOUT_OVERRIDE_MS: AtomicU64 = AtomicU64::new(0);
static GATE_ONLY_STEPS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn acquire_gate_scope_lock() {
    let (lock, cvar) = &GATE_SCOPE_LOCK;
    if let Ok(mut active) = lock.lock() {
        while *active {
            match cvar.wait(active) {
                Ok(guard) => active = guard,
                Err(_) => return,
            }
        }
        *active = true;
    }
}

fn release_gate_scope_lock() {
    let (lock, cvar) = &GATE_SCOPE_LOCK;
    if let Ok(mut active) = lock.lock() {
        *active = false;
        cvar.notify_one();
    }
}

/// RAII guard serializing concurrent gate scopes and restoring global timeout / `--only` state on drop.
#[derive(Debug)]
pub(crate) struct GateScopeGuard {
    prev_timeout_ms: u64,
    prev_only_steps: Vec<String>,
}

impl GateScopeGuard {
    /// Acquires exclusive gate-override scope, installs `timeout_secs` and `only_steps`,
    /// and restores previous values when dropped (including during unwind).
    #[must_use]
    pub(crate) fn enter(timeout_secs: Option<u64>, only_steps: Vec<String>) -> Self {
        acquire_gate_scope_lock();
        let timeout_ms = timeout_secs
            .filter(|&s| s > 0)
            .map_or(0, |s| s.saturating_mul(1_000));
        let prev_timeout_ms = GATE_TIMEOUT_OVERRIDE_MS.swap(timeout_ms, Ordering::AcqRel);
        let prev_only_steps = match GATE_ONLY_STEPS.lock() {
            Ok(mut guard) => std::mem::replace(&mut *guard, only_steps),
            Err(_) => Vec::new(),
        };
        Self {
            prev_timeout_ms,
            prev_only_steps,
        }
    }
}

impl Drop for GateScopeGuard {
    fn drop(&mut self) {
        GATE_TIMEOUT_OVERRIDE_MS.store(self.prev_timeout_ms, Ordering::Release);
        if let Ok(mut guard) = GATE_ONLY_STEPS.lock() {
            *guard = std::mem::take(&mut self.prev_only_steps);
        }
        release_gate_scope_lock();
    }
}

#[cfg(test)]
fn set_gate_timeout_override_secs(secs: Option<u64>) {
    let ms = secs
        .filter(|&s| s > 0)
        .map_or(0, |s| s.saturating_mul(1_000));
    GATE_TIMEOUT_OVERRIDE_MS.store(ms, Ordering::Release);
}

/// Resolves the active per-step gate timeout in milliseconds, honoring `--timeout` first,
/// then `UNSLOPPY_GATE_TIMEOUT_SECS`, then `GATE_STEP_TIMEOUT_MS` (600 s).
#[must_use]
pub fn gate_step_timeout_ms() -> u64 {
    let cli_ms = GATE_TIMEOUT_OVERRIDE_MS.load(Ordering::Acquire);
    if cli_ms > 0 {
        return cli_ms;
    }
    env_var("GATE_TIMEOUT_SECS")
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&secs| secs > 0)
        .map_or(GATE_STEP_TIMEOUT_MS, |secs| secs.saturating_mul(1_000))
}

#[cfg(test)]
fn set_gate_only_steps(only_steps: Vec<String>) {
    if let Ok(mut guard) = GATE_ONLY_STEPS.lock() {
        *guard = only_steps;
    }
}

/// Returns `true` when `skip_steps` matches either the bare step name or the monorepo-qualified name,
/// or when `--only` is active and does not include this step.
#[must_use]
pub fn should_skip_step(skip_steps: &[String], base_name: &str, qualified_name: &str) -> bool {
    if skip_steps
        .iter()
        .any(|s| s == base_name || s == qualified_name)
    {
        return true;
    }
    if let Ok(guard) = GATE_ONLY_STEPS.lock()
        && !guard.is_empty()
    {
        return !guard.iter().any(|s| s == base_name || s == qualified_name);
    }
    false
}

/// Qualifies `base_name` with `(sub_prefix)` when running inside a nested monorepo root.
#[must_use]
pub fn qualify_step_name(base_name: &str, sub_prefix: &str) -> String {
    if sub_prefix.is_empty() {
        base_name.to_string()
    } else {
        format!("{base_name}({sub_prefix})")
    }
}

/// Executes `program` cleanly with `GATE_STEP_TIMEOUT_MS` and builds a `Layer::BuildD1` `StepResult`.
#[must_use]
pub fn run_bounded_step(
    name: &str,
    program: &str,
    args: &[&str],
    root: &Path,
    ok_summary: &str,
    fail_summary: &str,
) -> StepResult {
    run_bounded_step_env(name, program, args, &[], root, ok_summary, fail_summary)
}

/// Executes `program` with custom `envs` and builds a `Layer::BuildD1` `StepResult`.
#[must_use]
pub fn run_bounded_step_env(
    name: &str,
    program: &str,
    args: &[&str],
    envs: &[(&str, &str)],
    root: &Path,
    ok_summary: &str,
    fail_summary: &str,
) -> StepResult {
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded_env(program, args, envs, root, timeout_ms);
    step_from_command_output(name, program, timeout_ms, outcome, ok_summary, fail_summary)
}

/// Converts bounded command execution output into a uniform `Layer::BuildD1` `StepResult`.
#[must_use]
pub fn step_from_command_output(
    name: &str,
    program: &str,
    timeout_ms: u64,
    outcome: Result<CommandOutput, String>,
    ok_summary: &str,
    fail_summary: &str,
) -> StepResult {
    match outcome {
        Ok(out) if out.timed_out => StepResult {
            name: name.to_string(),
            layer: Layer::BuildD1,
            status: Status::Fail,
            duration_ms: out.duration_ms,
            summary: format!(
                "Step timed out after {}s while running `{program}` (override with `--timeout <secs>` or `UNSLOPPY_GATE_TIMEOUT_SECS`).",
                timeout_ms / 1_000
            ),
            details: Vec::new(),
            test_counts: None,
        },
        Ok(out) if out.exit_code == Some(0) => StepResult {
            name: name.to_string(),
            layer: Layer::BuildD1,
            status: Status::Pass,
            duration_ms: out.duration_ms,
            summary: ok_summary.to_string(),
            details: Vec::new(),
            test_counts: None,
        },
        Ok(out) => StepResult {
            name: name.to_string(),
            layer: Layer::BuildD1,
            status: Status::Fail,
            duration_ms: out.duration_ms,
            summary: fail_summary.to_string(),
            details: collect_failure_tail(&out.stdout, &out.stderr),
            test_counts: None,
        },
        Err(err) => StepResult {
            name: name.to_string(),
            layer: Layer::BuildD1,
            status: Status::Fail,
            duration_ms: 0,
            summary: err,
            details: Vec::new(),
            test_counts: None,
        },
    }
}

/// Returns `true` when Cargo/rustc output indicates a hard compilation failure (syntax, type,
/// borrow, name-resolution, or build-script error) rather than Clippy-only `-D warnings` lints.
#[must_use]
pub fn is_rust_compile_failure(stdout: &str, stderr: &str) -> bool {
    let mut has_error_code = false;
    let mut has_build_script_err = false;
    let mut has_abort = false;
    let mut has_clippy_lint_marker = false;
    let mut non_clippy_error_line = false;

    for line in stderr.lines().chain(stdout.lines()) {
        let t = line.trim();
        if t.starts_with("error[E") {
            has_error_code = true;
        } else if t.starts_with("error: failed to run custom build command")
            || t.starts_with("error: expected ")
            || t.starts_with("error: unexpected ")
            || t.starts_with("error: cannot ")
            || t.starts_with("error: couldn't read ")
            || t.starts_with("error: failed to parse manifest")
            || t.starts_with("error: no matching package")
            || t.starts_with("error: failed to select a version")
        {
            has_build_script_err = true;
        } else if t.starts_with("error: aborting due to") {
            has_abort = true;
        } else if t.contains("rust-lang.github.io/rust-clippy")
            || t.contains("#[deny(warnings)]")
            || t.contains("-D warnings")
            || t.contains("clippy::")
        {
            has_clippy_lint_marker = true;
        } else if is_rustc_non_summary_error(t) {
            non_clippy_error_line = true;
        }
    }

    if has_error_code || has_build_script_err {
        return true;
    }
    has_abort && non_clippy_error_line && !has_clippy_lint_marker
}

fn is_rustc_non_summary_error(trimmed: &str) -> bool {
    trimmed.starts_with("error: ")
        && !trimmed.starts_with("error: could not compile")
        && !trimmed.starts_with("error: aborting due to")
}

/// Resolves relative sub-project roots into `(rel_prefix, absolute_path)` pairs, defaulting to root.
#[must_use]
pub fn resolve_sub_targets(root: &Path, sub_roots: &[String]) -> Vec<(String, PathBuf)> {
    if sub_roots.is_empty() {
        return vec![(String::new(), root.to_path_buf())];
    }
    sub_roots
        .iter()
        .map(|sub| {
            let path = if sub.is_empty() {
                root.to_path_buf()
            } else {
                root.join(sub)
            };
            (sub.clone(), path)
        })
        .collect()
}

/// Joins scoped worker thread handles and appends any completed [`StepResult`]s to `steps`.
pub fn join_step_handles(
    handles: Vec<std::thread::ScopedJoinHandle<'_, StepResult>>,
    steps: &mut Vec<StepResult>,
) {
    for handle in handles {
        if let Ok(res) = handle.join() {
            steps.push(res);
        }
    }
}

/// Joins an optional scoped worker thread handle and appends its [`StepResult`] if present.
pub fn join_optional_step_handle(
    handle: Option<std::thread::ScopedJoinHandle<'_, StepResult>>,
    steps: &mut Vec<StepResult>,
) {
    if let Some(h) = handle
        && let Ok(res) = h.join()
    {
        steps.push(res);
    }
}

/// Pushes `step` onto `steps` and returns `true` if `step.status == Status::Fail`.
pub fn push_step_checking_failure(steps: &mut Vec<StepResult>, step: StepResult) -> bool {
    let failed = step.status == Status::Fail;
    steps.push(step);
    failed
}

/// Counts concrete rustc error headlines (`error[E...]` or non-summary `error:` lines) in Cargo output.
#[must_use]
pub fn count_rust_compile_errors(stdout: &str, stderr: &str) -> usize {
    stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .filter(|t| {
            t.starts_with("error[E")
                || (is_rustc_non_summary_error(t)
                    && !t.starts_with("error: target ")
                    && !t.starts_with("error: process didn't exit"))
        })
        .count()
}

/// Extracts up to 28 high-signal diagnostic lines from stderr/stdout, prioritizing rustc compiler
/// errors (`error[E...]` + `--> file:line:col` + `help:`) and `build.rs` failures over trailing noise.
#[must_use]
pub fn collect_failure_tail(stdout: &str, stderr: &str) -> Vec<String> {
    let all: Vec<String> = stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .map(ToString::to_string)
        .collect();
    if all.len() <= 28 {
        return all;
    }
    if let Some(pos) = all.iter().position(|l| {
        l.contains("--- stderr")
            || l.contains("CMake Error")
            || l.contains("error: failed to run custom build command")
    }) {
        let mut focused: Vec<String> = all[pos..].iter().take(20).cloned().collect();
        let tail_start = all.len().saturating_sub(7);
        if tail_start > pos + focused.len() {
            focused.push("...".to_string());
            focused.extend(all[tail_start..].iter().cloned());
        }
        return focused;
    }
    let mut compiler_lines = Vec::new();
    let mut keep_context = 0usize;
    for line in &all {
        let t = line.trim();
        let is_header = t.starts_with("error[E") || is_rustc_non_summary_error(t);
        if is_header {
            compiler_lines.push(line.clone());
            keep_context = 4;
        } else if keep_context > 0
            && (t.starts_with("-->")
                || t.starts_with('|')
                || t.starts_with("help:")
                || t.starts_with("note:")
                || t.chars().next().is_some_and(|c| c.is_ascii_digit()))
        {
            compiler_lines.push(line.clone());
            keep_context -= 1;
        } else if t.starts_with("error: could not compile")
            || t.starts_with("error: aborting due to")
        {
            compiler_lines.push(line.clone());
            keep_context = 0;
        } else {
            keep_context = 0;
        }
        if compiler_lines.len() >= 28 {
            break;
        }
    }
    if !compiler_lines.is_empty() {
        return compiler_lines;
    }
    all[all.len() - 28..].to_vec()
}

/// Computes a smooth, density-normalized 0..=100 audit health score so large repositories
/// show measurable progress between e.g. 116 errors and 23 errors instead of clamping to 0.
#[must_use]
pub fn compute_audit_score(errors: usize, warnings: usize, files_scanned: usize) -> u32 {
    if errors == 0 && warnings == 0 {
        return 100;
    }
    let errors_u128 = u128::try_from(errors).unwrap_or(u128::MAX / 20);
    let warnings_u128 = u128::try_from(warnings).unwrap_or(u128::MAX / 20);
    let penalty = errors_u128
        .saturating_mul(15)
        .saturating_add(warnings_u128.saturating_mul(5));
    let scale = u128::try_from(files_scanned.max(1))
        .unwrap_or(600)
        .saturating_mul(4)
        .clamp(60, 600);
    let num = 100_u128.saturating_mul(scale);
    let den = scale.saturating_add(penalty);
    let rounded = num.saturating_mul(2).saturating_add(den) / den.saturating_mul(2);
    u32::try_from(rounded.clamp(1, 99)).unwrap_or(1)
}

/// Merges duplicate `unsloppy.toml` init actions across multiple detected language packs so
/// mixed-language repositories (e.g. Rust + TypeScript) list every detected language.
#[must_use]
pub fn merge_init_actions(actions: Vec<InitAction>, enabled_langs: &[Lang]) -> Vec<InitAction> {
    let mut lang_names: Vec<&'static str> = enabled_langs
        .iter()
        .filter_map(|l| match l {
            Lang::Rust => Some("rust"),
            Lang::Go => Some("go"),
            Lang::TypeScript => Some("typescript"),
            Lang::Agnostic | Lang::CrossWire => None,
        })
        .collect();
    lang_names.sort_unstable();
    lang_names.dedup();
    let langs_line = format!(
        "languages = [{}]",
        lang_names
            .iter()
            .map(|n| format!("\"{n}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut merged = Vec::with_capacity(actions.len());
    for mut action in actions {
        if !seen.insert(action.rel_path.clone()) {
            continue;
        }
        if action.rel_path == "unsloppy.toml" && !lang_names.is_empty() {
            let replaced: Vec<String> = action
                .content
                .lines()
                .map(|line| {
                    if line.trim_start().starts_with("languages = [") {
                        langs_line.clone()
                    } else {
                        line.to_string()
                    }
                })
                .collect();
            action.content = format!(
                "{}
",
                replaced.join(
                    "
"
                )
            );
        }
        merged.push(action);
    }
    merged
}

/// Returns `true` when `.github/workflows` contains at least one `.yml` or `.yaml` workflow file.
#[must_use]
pub fn repo_has_gha_workflows(root: &Path) -> bool {
    let wf_dir = root.join(".github/workflows");
    let Ok(entries) = std::fs::read_dir(&wf_dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.ends_with(".yml") || n.ends_with(".yaml"))
    })
}

/// Runs `zizmor --offline .github/workflows` when installed, or emits a `Degraded` step with install hint.
#[must_use]
pub fn run_gha_zizmor_step(root: &Path) -> StepResult {
    if probe_tool("zizmor", "--version", root).is_none() {
        return StepResult {
            name: "gha_zizmor".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "GitHub Actions workflows found, but `zizmor` is missing.".to_string(),
            details: vec![
                "Install: brew install zizmor or cargo install zizmor --locked".to_string(),
            ],
            test_counts: None,
        };
    }
    run_bounded_step(
        "gha_zizmor",
        "zizmor",
        &["--offline", "--no-progress", ".github/workflows"],
        root,
        "`zizmor --offline .github/workflows` passed cleanly",
        "zizmor detected GitHub Actions workflow security findings.",
    )
}

/// Evaluates `.unsloppy/baseline.json` (falling back to `.deslop/baseline.json`) regressions against `findings`.
///
/// # Errors
/// Returns an error if reading or parsing the baseline file fails.
pub fn evaluate_optional_baseline(
    root: &Path,
    findings: &[unsloppy_schema::types::Finding],
    existing_files: &BTreeSet<String>,
) -> Result<Vec<String>, String> {
    let Some((_, baseline_path)) = resolve_state_file(root, "baseline.json") else {
        return Ok(Vec::new());
    };
    let raw = fs::read_to_string(&baseline_path).map_err(|err| {
        format!(
            "Failed reading ratchet baseline '{}': {err}.",
            baseline_path.display()
        )
    })?;
    let baseline = parse_baseline_json(&raw)?;
    let mut current: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    for f in findings {
        *current
            .entry(f.rule_id.clone())
            .or_default()
            .entry(f.file.clone())
            .or_insert(0) += 1;
    }
    let report = evaluate_ratchet(&baseline, &current, existing_files, &BTreeSet::new());
    Ok(report.regressions)
}

#[cfg(test)]
mod tests {
    use super::{
        GateScopeGuard, collect_failure_tail, compute_audit_score, count_rust_compile_errors,
        gate_step_timeout_ms, is_rust_compile_failure, set_gate_only_steps,
        set_gate_timeout_override_secs, should_skip_step,
    };

    #[test]
    fn gate_scope_guard_restores_prior_state_on_drop_and_unwind() {
        set_gate_timeout_override_secs(Some(42));
        set_gate_only_steps(vec!["prior_step".to_string()]);
        assert_eq!(gate_step_timeout_ms(), 42_000);
        assert!(!should_skip_step(&[], "prior_step", "prior_step"));
        assert!(should_skip_step(&[], "scoped_step", "scoped_step"));

        {
            let _guard = GateScopeGuard::enter(Some(9), vec!["scoped_step".to_string()]);
            assert_eq!(gate_step_timeout_ms(), 9_000);
            assert!(!should_skip_step(&[], "scoped_step", "scoped_step"));
            assert!(should_skip_step(&[], "prior_step", "prior_step"));
        }

        assert_eq!(gate_step_timeout_ms(), 42_000);
        assert!(!should_skip_step(&[], "prior_step", "prior_step"));
        assert!(should_skip_step(&[], "scoped_step", "scoped_step"));

        let unwound = std::panic::catch_unwind(|| {
            let _guard = GateScopeGuard::enter(Some(7), vec!["panic_step".to_string()]);
            assert_eq!(gate_step_timeout_ms(), 7_000);
            assert!(!should_skip_step(&[], "panic_step", "panic_step"));
            std::panic::resume_unwind(Box::new("simulated gate unwind"));
        });
        assert!(unwound.is_err());

        assert_eq!(gate_step_timeout_ms(), 42_000);
        assert!(!should_skip_step(&[], "prior_step", "prior_step"));
        assert!(should_skip_step(&[], "panic_step", "panic_step"));

        // Confirm scope lock remains usable after unwind.
        {
            let _guard = GateScopeGuard::enter(Some(15), Vec::new());
            assert_eq!(gate_step_timeout_ms(), 15_000);
            assert!(!should_skip_step(&[], "any_step", "any_step"));
        }
        assert_eq!(gate_step_timeout_ms(), 42_000);

        set_gate_timeout_override_secs(None);
        set_gate_only_steps(Vec::new());
    }

    #[test]
    fn detects_rustc_compile_failure_distinct_from_clippy_warnings() {
        let compile_err = "error[E0308]: mismatched types\n  --> src/lib.rs:4:5\n   |\n4  |     \"oops\"\n   |     ^^^^^^ expected `usize`, found `&str`\nerror: could not compile `demo` (lib) due to 1 previous error\n";
        assert!(is_rust_compile_failure("", compile_err));
        assert_eq!(count_rust_compile_errors("", compile_err), 1);

        let clippy_only = "error: redundant clone\n  --> src/lib.rs:8:12\n   = help: for further information visit https://rust-lang.github.io/rust-clippy/master/index.html#redundant_clone\n   = note: `-D warnings` implied by `-D warnings`\nerror: aborting due to 1 previous error\n";
        assert!(!is_rust_compile_failure("", clippy_only));
    }

    #[test]
    fn failure_tail_prioritizes_compiler_errors_over_trailing_noise() {
        let mut stderr = String::new();
        stderr.push_str("error[E0425]: cannot find value `missing` in this scope\n");
        stderr.push_str("  --> src/main.rs:12:9\n");
        stderr.push_str("help: a local variable with a similar name exists\n");
        for i in 0..40 {
            stderr.push_str(&format!("   Compiling dep_{i} v0.1.0\n"));
        }
        let tail = collect_failure_tail("", &stderr);
        assert!(tail.iter().any(|l| l.contains("error[E0425]")));
        assert!(tail.iter().any(|l| l.contains("src/main.rs:12:9")));
    }

    #[test]
    fn compute_audit_score_is_monotonic_bounded_and_overflow_safe() {
        assert_eq!(compute_audit_score(0, 0, 100), 100);
        // scale = clamp(10 * 4, 60, 600) = 60, penalty = 15 -> 100 * 60 / 75 = 80
        assert_eq!(compute_audit_score(1, 0, 10), 80);
        // Half-up tie check: scale = 60, penalty = 10 -> 6000 / 70 = 85.71 -> 86
        assert_eq!(compute_audit_score(0, 2, 10), 86);
        let many_errors = compute_audit_score(116, 0, 200);
        let fewer_errors = compute_audit_score(23, 0, 200);
        assert!(fewer_errors > many_errors);
        assert!((1..=99).contains(&many_errors));
        // Extreme counts never overflow or drop below 1
        assert_eq!(compute_audit_score(usize::MAX, usize::MAX, usize::MAX), 1);
    }
}
