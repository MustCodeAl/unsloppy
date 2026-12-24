//! Companion toolchain & agent probes for `deslop doctor` (`mise`, `tokensave`, `anti-slop`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use core_contract::types::{Layer, Phase, RepoConfig, Status, StepResult};

use crate::companion_antislop::detect_antislop_install;
use crate::pack::{DoctorCheck, FailFastMode, ProbeLevel, missing_tool_step};
use crate::step_exec::{run_bounded_step, should_skip_step};

/// Deduplicates doctor checks by tool `name`, preserving first-seen order across polyglot packs.
pub(crate) fn dedup_doctor_checks(checks: &mut Vec<DoctorCheck>) {
    let mut seen = BTreeSet::new();
    checks.retain(|c| seen.insert(c.name.clone()));
}

/// Probes optional workspace companions (`mise`, `tokensave`, and `anti-slop`).
#[must_use]
pub(crate) fn probe_companions(root: &Path) -> Vec<DoctorCheck> {
    let mut out = vec![
        probe_mise(root),
        probe_tokensave(root),
        probe_antislop(root),
        probe_rust_anything(root),
        probe_fast_anything(root),
    ];
    if crate::step_exec::repo_has_gha_workflows(root) {
        out.push(match core_io::probe_tool("zizmor", "--version", root) {
            Some(ver) => DoctorCheck {
                name: "zizmor".to_string(),
                level: ProbeLevel::Healthy,
                observation: ver,
                action: String::new(),
            },
            None => DoctorCheck {
                name: "zizmor".to_string(),
                level: ProbeLevel::Degraded,
                observation: "not installed".to_string(),
                action: "Install `zizmor` (`brew install zizmor` or `cargo install zizmor --locked`) for PrePr workflow security audits.".to_string(),
            },
        });
    }
    out
}

fn probe_mise(root: &Path) -> DoctorCheck {
    match core_io::probe_tool("mise", "--version", root) {
        Some(ver) => {
            let project_cfg = ["mise.toml", ".mise.toml"]
                .iter()
                .find(|rel| root.join(rel).is_file())
                .copied();
            let has_mbx_opt = mise_has_mr_boxington(root);
            let detail = match (project_cfg, has_mbx_opt) {
                (Some(cfg), true) => format!("{ver}; {cfg} present (mr_boxington = true)"),
                (Some(cfg), false) => format!("{ver}; {cfg} present"),
                (None, true) => format!("{ver}; global mr_boxington = true enabled"),
                (None, false) => format!("{ver}; no project mise.toml (optional)"),
            };
            DoctorCheck {
                name: "mise".to_string(),
                level: ProbeLevel::Healthy,
                observation: detail,
                action: String::new(),
            }
        }
        None => DoctorCheck {
            name: "mise".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install `mise` (https://mise.jdx.dev) for reproducible polyglot toolchains and optional native `mr-boxington` integration.".to_string(),
        },
    }
}

fn mise_has_mr_boxington(root: &Path) -> bool {
    let mut candidates = vec![root.join("mise.toml"), root.join(".mise.toml")];
    if let Some(home) = home_dir() {
        candidates.push(home.join(".config/mise/config.toml"));
    }
    candidates.into_iter().any(|path| {
        fs::read_to_string(path).is_ok_and(|raw| {
            raw.lines().any(|line| {
                let clean = line.split('#').next().unwrap_or("");
                clean.contains("mr_boxington") && clean.contains("true")
            })
        })
    })
}

fn probe_tokensave(root: &Path) -> DoctorCheck {
    match core_io::probe_tool("tokensave", "--version", root) {
        Some(ver) if root.join(".tokensave").is_dir() => DoctorCheck {
            name: "tokensave".to_string(),
            level: ProbeLevel::Healthy,
            observation: format!("{ver}; project graph initialized (.tokensave/)"),
            action: String::new(),
        },
        Some(ver) => DoctorCheck {
            name: "tokensave".to_string(),
            level: ProbeLevel::Degraded,
            observation: format!("{ver}; project not indexed yet"),
            action: "Run `tokensave init` to build the local semantic code graph (.tokensave/) and `tokensave install` to wire coding agents.".to_string(),
        },
        None => DoctorCheck {
            name: "tokensave".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install `tokensave` (`cargo install tokensave` or `brew install aovestdipaperino/tap/tokensave`) for local semantic code-graph MCP intelligence.".to_string(),
        },
    }
}

fn probe_antislop(root: &Path) -> DoctorCheck {
    let has_design = root.join("DESIGN.md").is_file()
        || root.join("design.md").is_file()
        || root.join("docs/DESIGN.md").is_file();
    if let Some(inst) = detect_antislop_install(root) {
        let mut details = Vec::new();
        if let Some(ver) = inst.version {
            details.push(format!("v{ver}"));
        }
        details.push(format!("{} ({})", inst.scope, inst.location));
        if let Some(mode) = inst.saved_mode {
            details.push(format!("mode={mode}"));
        }
        if inst.contrast_script.is_some() {
            details.push("contrast-check.py ready".to_string());
        }
        details.push(if has_design {
            "DESIGN.md present".to_string()
        } else {
            "add DESIGN.md for UI direction".to_string()
        });
        details.extend(inst.warnings);
        return DoctorCheck {
            name: "anti-slop".to_string(),
            level: ProbeLevel::Healthy,
            observation: details.join("; "),
            action: String::new(),
        };
    }

    DoctorCheck {
        name: "anti-slop".to_string(),
        level: ProbeLevel::Degraded,
        observation: "not installed".to_string(),
        action: "Install `anti-slop` (40 rules R-01..R-40 + WCAG contrast checker) via `npx antislop-ai` or `agy plugin install https://github.com/miqdadbadjuber/anti-slop`.".to_string(),
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn probe_rust_anything(root: &Path) -> DoctorCheck {
    match core_io::probe_tool("rust-anything", "--version", root) {
        Some(ver) => DoctorCheck {
            name: "rust-anything".to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        },
        None => DoctorCheck {
            name: "rust-anything".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install `rust-anything` (`cargo install rust-anything` or `npm install -g rust-anything`, then `rust-anything setup`) to record, replay, and gate incremental Rust ports (https://github.com/erkamyaman/rust-anything).".to_string(),
        },
    }
}

fn probe_fast_anything(root: &Path) -> DoctorCheck {
    match core_io::probe_tool("fast-anything", "--version", root) {
        Some(ver) => DoctorCheck {
            name: "fast-anything".to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        },
        None => DoctorCheck {
            name: "fast-anything".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install `fast-anything` (`npm i -g @el4cteo/fast-anything`, then `fast-anything doctor`) to profile hotspots and verify speedup/memory patches (https://github.com/EL4CTEO/fast-anything).".to_string(),
        },
    }
}

pub(crate) fn merge_with_steps(target: &mut Vec<String>, extra: &[String]) -> Result<(), String> {
    const ALL: &[&str] = &[
        "audit",
        "geiger",
        "llvm-cov",
        "careful",
        "mutants",
        "anneal",
        "hakari",
        "vet",
        "rust-anything",
        "fast-anything",
    ];
    for raw in extra {
        let norm = raw.trim().to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        if norm == "all" {
            for &name in ALL {
                if !target.iter().any(|existing| existing == name) {
                    target.push(name.to_string());
                }
            }
            continue;
        }
        let canonical = match norm.as_str() {
            "audit" | "cargo-audit" | "rust_audit" => "audit",
            "geiger" | "cargo-geiger" | "rust_geiger" => "geiger",
            "llvm-cov" | "llvm_cov" | "cargo-llvm-cov" | "rust_llvm_cov" | "cov" | "coverage" => {
                "llvm-cov"
            }
            "careful" | "cargo-careful" | "rust_careful" => "careful",
            "mutants" | "cargo-mutants" | "rust_mutants" => "mutants",
            "anneal" | "cargo-anneal" | "rust_anneal" => "anneal",
            "hakari" | "cargo-hakari" | "cargo_hakari" | "rust_hakari" => "hakari",
            "vet" | "cargo-vet" | "rust_vet" => "vet",
            "rust-anything" | "rust_anything" => "rust-anything",
            "fast-anything" | "fast_anything" => "fast-anything",
            _ => {
                return Err(format!(
                    "Unknown `--with` tool '{raw}'. Supported: audit, geiger, llvm-cov, careful, mutants, anneal, hakari, vet, rust-anything, fast-anything, all."
                ));
            }
        };
        if !target.iter().any(|existing| existing == canonical) {
            target.push(canonical.to_string());
        }
    }
    Ok(())
}

pub(crate) fn run_companion_gate_steps(
    root: &Path,
    phase: Phase,
    skip_steps: &[String],
    fail_fast: FailFastMode,
    config: &RepoConfig,
    steps: &mut Vec<StepResult>,
) -> bool {
    let wanted = |key: &str| config.rust_deep_checks.iter().any(|item| item == key);
    let has_rust_anything =
        root.join(".rust-anything").exists() || root.join("rust-anything.toml").is_file();
    if (wanted("rust-anything") || (phase == Phase::PrePr && has_rust_anything))
        && !should_skip_step(skip_steps, "rust_anything", "rust_anything")
    {
        let res = run_rust_anything_step(root);
        let failed = res.status == Status::Fail;
        steps.push(res);
        if failed && fail_fast == FailFastMode::StopOnFailure {
            return true;
        }
    }

    let has_fast_anything =
        root.join(".fast-anything").exists() || root.join("fast-anything.json").is_file();
    if (wanted("fast-anything") || (phase == Phase::PrePr && has_fast_anything))
        && !should_skip_step(skip_steps, "fast_anything", "fast_anything")
    {
        let res = run_fast_anything_step(root);
        let failed = res.status == Status::Fail;
        steps.push(res);
        if failed && fail_fast == FailFastMode::StopOnFailure {
            return true;
        }
    }

    false
}

fn run_rust_anything_step(root: &Path) -> StepResult {
    if core_io::probe_tool("rust-anything", "--version", root).is_none() {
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
    if core_io::probe_tool("fast-anything", "--version", root).is_none() {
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
