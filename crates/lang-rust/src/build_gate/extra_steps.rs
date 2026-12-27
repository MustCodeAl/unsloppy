//! Auxiliary Rust D1 gate steps (`cargo-deny`, `cargo-shear`/`machete`, `deslop-please`,
//! `cargo-deslopfy`, and test command runner helpers).

use std::path::{Path, PathBuf};

use unsloppy_engine::companion_deslop_please::{parse_semver_triple, run_deslop_please_gate_step};
use unsloppy_engine::pack::missing_tool_step;
use unsloppy_engine::step_exec::{
    gate_step_timeout_ms, run_bounded_step, step_from_command_output,
};
use unsloppy_schema::types::{Layer, RepoConfig, Status, StepResult};
use unsloppy_sys::{probe_tool, run_command_bounded};

use super::helpers::parse_cargo_test_counts;

pub(crate) fn find_deny_config(root: &Path) -> Option<PathBuf> {
    let mut cur = Some(root);
    for _ in 0..=4 {
        let dir = cur?;
        let candidate = dir.join("deny.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        cur = dir.parent();
    }
    None
}

pub(crate) fn is_binary_only_single_crate(root: &Path) -> bool {
    if root.join("src/lib.rs").is_file() {
        return false;
    }
    let Ok(toml) = std::fs::read_to_string(root.join("Cargo.toml")) else {
        return false;
    };
    !toml.contains("[workspace]") && !toml.contains("[lib]")
}

pub(crate) fn run_deny_step(root: &Path, _cfg: &RepoConfig) -> StepResult {
    let Some(deny_cfg) = find_deny_config(root) else {
        return StepResult {
            name: "rust_deny".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "No `deny.toml` found in crate or parent directories; license and advisory checks were skipped. Run `unsloppy init --apply` to create one.".to_string(),
            details: Vec::new(),
            test_counts: None,
        };
    };
    if probe_tool("cargo-deny", "--version", root).is_none() {
        return missing_tool_step("rust_deny", "cargo install cargo-deny --locked");
    }
    let cfg_str = deny_cfg.to_string_lossy().to_string();
    let args: Vec<&str> = if deny_cfg.parent() == Some(root) {
        vec!["deny", "check"]
    } else {
        vec!["deny", "--config", cfg_str.as_str(), "check"]
    };
    run_bounded_step(
        "rust_deny",
        "cargo",
        &args,
        root,
        "cargo-deny passed licenses, advisories, bans, and sources",
        "cargo-deny reported license, ban, or security issues.",
    )
}

pub(crate) fn run_machete_step(root: &Path, _cfg: &RepoConfig) -> StepResult {
    if probe_tool("cargo-shear", "--version", root).is_some()
        || run_command_bounded("cargo", &["shear", "--version"], root, 2_000)
            .is_ok_and(|o| o.exit_code == Some(0))
    {
        return run_bounded_step(
            "rust_machete",
            "cargo",
            &["shear"],
            root,
            "No unused Cargo dependencies found (cargo-shear)",
            "Unused dependencies found by cargo-shear — remove them to speed up builds.",
        );
    }
    if probe_tool("cargo-machete", "--version", root).is_none() {
        return missing_tool_step(
            "rust_machete",
            "cargo install cargo-shear --locked (or cargo-machete)",
        );
    }
    run_bounded_step(
        "rust_machete",
        "cargo-machete",
        &["."],
        root,
        "No unused Cargo dependencies found",
        "Unused dependencies found in Cargo.toml — remove them to speed up builds.",
    )
}

pub(crate) fn run_deslop_please_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    run_deslop_please_gate_step("rust_deslop_please", "rust", root, cfg)
}

pub(crate) fn run_deslopfy_step(root: &Path, _cfg: &RepoConfig) -> StepResult {
    const MIN_DESLOPFY_VERSION: (u64, u64, u64) = (0, 5, 0);
    let direct_ver = probe_tool("cargo-deslopfy", "--version", root);
    let detected_ver = direct_ver.clone().or_else(|| {
        run_command_bounded("cargo", &["deslopfy", "--version"], root, 3_000)
            .ok()
            .filter(|out| out.exit_code == Some(0))
            .map(|out| out.stdout.trim().to_string())
            .filter(|s| !s.is_empty())
    });
    let available = detected_ver.is_some()
        || run_command_bounded("cargo", &["deslopfy", "--help"], root, 3_000)
            .is_ok_and(|out| out.exit_code == Some(0));
    if !available {
        return missing_tool_step("rust_deslopfy", "cargo install deslopfy --locked");
    }
    if let Some(ref ver) = detected_ver
        && parse_semver_triple(ver).is_some_and(|v| v < MIN_DESLOPFY_VERSION)
    {
        return StepResult {
            name: "rust_deslopfy".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: format!(
                "Installed `cargo-deslopfy` ({ver}) is older than v0.5.0; upgrade required."
            ),
            details: vec!["Upgrade: cargo install deslopfy --locked --force".to_string()],
            test_counts: None,
        };
    }
    let program = if direct_ver.is_some() {
        "cargo-deslopfy"
    } else {
        "cargo"
    };
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded(program, &["deslopfy"], root, timeout_ms);
    let warnings: Vec<String> = outcome
        .as_ref()
        .ok()
        .filter(|o| !o.timed_out)
        .map(|o| {
            o.stdout
                .lines()
                .chain(o.stderr.lines())
                .map(str::trim)
                .filter(|l| l.starts_with("deslopfy: warning:"))
                .take(8)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default();
    let stale_baseline = outcome.as_ref().ok().is_some_and(|o| {
        o.stdout.contains("baseline is stale")
            || o.stderr.contains("baseline is stale")
            || o.stdout.contains("cargo deslopfy baseline")
    });
    let fail_summary = if stale_baseline {
        "deslopfy baseline is stale (violation counts shrunk) — run `cargo deslopfy baseline` to regenerate deslopfy-baseline.toml."
    } else {
        "deslopfy reported AI-slop or bug-prone Rust patterns — fix the findings or configure deslopfy.toml."
    };
    let mut step = step_from_command_output(
        "rust_deslopfy",
        program,
        timeout_ms,
        outcome,
        "deslopfy passed with zero AI-slop or bug-prone Rust findings",
        fail_summary,
    );
    if step.status == Status::Pass && !warnings.is_empty() {
        step.details = warnings;
    }
    step
}

pub(crate) fn run_test_cmd_step(
    name: &str,
    program: &str,
    args: &[&str],
    root: &Path,
    ok_summary: &str,
    fail_summary: &str,
) -> StepResult {
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded(program, args, root, timeout_ms);
    let counts = outcome
        .as_ref()
        .ok()
        .filter(|out| !out.timed_out && out.exit_code == Some(0))
        .and_then(|out| parse_cargo_test_counts(&out.stdout, &out.stderr));
    let mut step =
        step_from_command_output(name, program, timeout_ms, outcome, ok_summary, fail_summary);
    step.test_counts = counts;
    step
}
