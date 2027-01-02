//! Planned companion gate steps and gate companion telemetry collation.

use std::path::Path;

use unsloppy_schema::types::{
    CompanionState, CompanionStatus, Layer, Phase, RepoConfig, Status, StepResult,
};

use crate::pack::{FailFastMode, missing_tool_step};
use crate::step_exec::{
    push_step_checking_failure, repo_has_gha_workflows, run_bounded_step, should_skip_step,
};

pub(crate) struct CompanionGateSpec {
    pub(crate) step_name: &'static str,
    pub(crate) runner: fn(&Path) -> StepResult,
}

#[must_use]
pub(crate) fn planned_companion_gate_steps(
    root: &Path,
    phase: Phase,
    skip_steps: &[String],
    config: &RepoConfig,
) -> Vec<CompanionGateSpec> {
    let wanted = |key: &str| config.rust_deep_checks.iter().any(|item| item == key);
    let mut specs = Vec::new();
    let has_rust_anything =
        root.join(".rust-anything").exists() || root.join("rust-anything.toml").is_file();
    if (wanted("rust-anything") || (phase == Phase::PrePr && has_rust_anything))
        && !should_skip_step(skip_steps, "rust_anything", "rust_anything")
    {
        specs.push(CompanionGateSpec {
            step_name: "rust_anything",
            runner: run_rust_anything_step,
        });
    }

    let has_fast_anything =
        root.join(".fast-anything").exists() || root.join("fast-anything.json").is_file();
    if (wanted("fast-anything") || (phase == Phase::PrePr && has_fast_anything))
        && !should_skip_step(skip_steps, "fast_anything", "fast_anything")
    {
        specs.push(CompanionGateSpec {
            step_name: "fast_anything",
            runner: run_fast_anything_step,
        });
    }
    specs
}

pub(crate) fn run_companion_gate_steps(
    root: &Path,
    phase: Phase,
    skip_steps: &[String],
    fail_fast: FailFastMode,
    config: &RepoConfig,
    steps: &mut Vec<StepResult>,
) -> bool {
    for spec in planned_companion_gate_steps(root, phase, skip_steps, config) {
        let res = (spec.runner)(root);
        if push_step_checking_failure(steps, res) && fail_fast == FailFastMode::StopOnFailure {
            return true;
        }
    }
    false
}

fn run_rust_anything_step(root: &Path) -> StepResult {
    if unsloppy_sys::probe_tool("rust-anything", "--version", root).is_none() {
        let mut step = missing_tool_step(
            "rust_anything",
            "cargo install rust-anything (or npm install -g rust-anything)",
        );
        step.layer = Layer::RuntimeD2;
        return step;
    }
    let mut res = run_bounded_step(
        "rust_anything",
        "rust-anything",
        &["obligations", ".", "--check"],
        root,
        "rust-anything verified all Rust port obligations and replay contracts cleanly",
        "rust-anything detected unverified port obligations or replay parity regressions.",
    );
    res.layer = Layer::RuntimeD2;
    res
}

fn run_fast_anything_step(root: &Path) -> StepResult {
    if unsloppy_sys::probe_tool("fast-anything", "--version", root).is_none() {
        let mut step = missing_tool_step("fast_anything", "npm i -g @el4cteo/fast-anything");
        step.layer = Layer::RuntimeD2;
        return step;
    }
    let mut res = run_bounded_step(
        "fast_anything",
        "fast-anything",
        &["check"],
        root,
        "fast-anything verified enabled optimizations and replay benchmarks cleanly",
        "fast-anything detected an output mismatch or performance regression.",
    );
    res.layer = Layer::RuntimeD2;
    res
}

pub(crate) fn collect_gate_companion_statuses(
    root: &Path,
    phase: Phase,
    skip_steps: &[String],
    companions: &[CompanionStatus],
    steps: &[StepResult],
) -> Vec<CompanionStatus> {
    let mut out = Vec::new();
    let d1_ran = |step_key: &str| {
        steps
            .iter()
            .find(|s| s.name == step_key || s.name.starts_with(&format!("{step_key}[")))
    };
    for item in companions {
        let upgraded = match item.name.as_str() {
            "zizmor" if phase != Phase::PrePr => CompanionState::Skipped {
                reason: if repo_has_gha_workflows(root) {
                    "phase".to_string()
                } else {
                    "no matching files".to_string()
                },
            },
            "zizmor" if should_skip_step(skip_steps, "gha_zizmor", "gha_zizmor") => {
                CompanionState::Skipped {
                    reason: "skipped via --skip".to_string(),
                }
            }
            "zizmor" if d1_ran("gha_zizmor").is_some() => match d1_ran("gha_zizmor") {
                Some(step)
                    if step.status == Status::Degraded && step.summary.contains("missing") =>
                {
                    CompanionState::Skipped {
                        reason: "not installed".to_string(),
                    }
                }
                _ => CompanionState::Ran,
            },
            "oxlint/biome" if d1_ran("ts_lint").is_some() => match d1_ran("ts_lint") {
                Some(step)
                    if step.status == Status::Degraded && step.summary.contains("missing") =>
                {
                    CompanionState::Skipped {
                        reason: "not installed".to_string(),
                    }
                }
                _ => CompanionState::Ran,
            },
            "auditmysite" if d1_ran("auditmysite").is_some() => CompanionState::Ran,
            _ => item.state.clone(),
        };
        out.push(CompanionStatus {
            name: item.name.clone(),
            state: upgraded,
        });
    }
    for (step_name, label) in [
        ("rust_anything", "rust-anything"),
        ("fast_anything", "fast-anything"),
        ("auditmysite", "auditmysite"),
    ] {
        if label == "auditmysite" && out.iter().any(|c| c.name == "auditmysite") {
            continue;
        }
        if let Some(step) = d1_ran(step_name) {
            let state = if step.status == Status::Degraded && step.summary.contains("missing") {
                CompanionState::Skipped {
                    reason: "not installed".to_string(),
                }
            } else {
                CompanionState::Ran
            };
            out.push(CompanionStatus {
                name: label.to_string(),
                state,
            });
        }
    }
    out
}
