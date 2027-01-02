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

use super::helpers::{
    latest_semver_baseline_tag, parse_cargo_test_counts, probe_deslopfy_subcommand_version,
};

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
    let Some(toml) = unsloppy_sys::read_cargo_manifest(root) else {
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
            "Unused dependencies found by cargo-shear; remove them to speed up builds.",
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
    let detected_ver = direct_ver
        .clone()
        .or_else(|| probe_deslopfy_subcommand_version(root));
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
        .map_or_default(|o| {
            o.trimmed_output_lines()
                .filter(|l| l.starts_with("deslopfy: warning:"))
                .take(8)
                .map(ToString::to_string)
                .collect()
        });
    let stale_baseline = outcome.as_ref().is_ok_and(|o| {
        o.stdout.contains("baseline is stale")
            || o.stderr.contains("baseline is stale")
            || o.stdout.contains("cargo deslopfy baseline")
    });
    let fail_summary = if stale_baseline {
        "deslopfy baseline is stale (violation counts shrunk): run `cargo deslopfy baseline` to regenerate deslopfy-baseline.toml."
    } else {
        "deslopfy reported AI-slop or bug-prone Rust patterns: fix the findings or configure deslopfy.toml."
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

pub(super) fn build_semver_checks_args(root: &Path, baseline_tag: Option<&str>) -> Vec<String> {
    let mut args = vec!["semver-checks".to_string(), "check-release".to_string()];
    let manifest = unsloppy_sys::read_cargo_manifest(root).unwrap_or_default();
    if manifest.contains("[workspace]") {
        args.push("--workspace".to_string());
    }
    if let Some(tag) = baseline_tag
        && !tag.trim().is_empty()
    {
        args.push("--baseline-rev".to_string());
        args.push(tag.trim().to_string());
    }
    args
}

pub(super) fn run_semver_checks_step(root: &Path) -> StepResult {
    if probe_tool("cargo-semver-checks", "--version", root).is_none() {
        return missing_tool_step(
            "rust_semver_checks",
            "cargo install cargo-semver-checks --locked",
        );
    }
    let baseline = latest_semver_baseline_tag(root);
    let owned = build_semver_checks_args(root, baseline.as_deref());
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    run_bounded_step(
        "rust_semver_checks",
        "cargo",
        &refs,
        root,
        "Public library API passed semver compatibility checks",
        "cargo-semver-checks detected a semver-breaking public API change.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_checks_args_include_workspace_and_baseline_rev() {
        let tmp = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            tmp.path().join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/a\"]\n",
        )
        .expect("write Cargo.toml");
        let args = build_semver_checks_args(tmp.path(), Some("v0.10.2"));
        assert_eq!(
            args,
            vec![
                "semver-checks",
                "check-release",
                "--workspace",
                "--baseline-rev",
                "v0.10.2",
            ]
        );
    }
}
