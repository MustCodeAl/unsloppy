//! Companion toolchain & agent probes for `deslop doctor` (`mise`, `tokensave`, `anti-slop`).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use unsloppy_sys::{ToolProbe, probe_tool_status};

use crate::companion_antislop::detect_antislop_install;
use crate::pack::{DoctorCheck, ProbeLevel, broken_doctor_check};

/// Deduplicates doctor checks by tool `name`, preserving first-seen order across polyglot packs.
pub(crate) fn dedup_doctor_checks(checks: &mut Vec<DoctorCheck>) {
    let mut seen = BTreeSet::new();
    checks.retain(|c| seen.insert(c.name.clone()));
}

/// Probes optional workspace companions (`mise`, `hk`, `pkl`, `tokensave`, `anti-slop`, etc.) concurrently.
#[must_use]
pub(crate) fn probe_companions(root: &Path) -> Vec<DoctorCheck> {
    let has_gha = crate::step_exec::repo_has_gha_workflows(root);
    std::thread::scope(|scope| {
        let h_mise = scope.spawn(|| probe_mise(root));
        let h_hk = scope.spawn(|| probe_hk(root));
        let h_pkl = scope.spawn(|| probe_pkl(root));
        let h_ts = scope.spawn(|| probe_tokensave(root));
        let h_anti = scope.spawn(|| probe_antislop(root));
        let h_ra = scope.spawn(|| probe_rust_anything(root));
        let h_fa = scope.spawn(|| probe_fast_anything(root));
        let h_zizmor = has_gha.then(|| {
            scope.spawn(|| {
                probe_simple_optional(
                    "zizmor",
                    "--version",
                    root,
                    "not installed",
                    "Install `zizmor` (`brew install zizmor` or `cargo install zizmor --locked`) for PrePr workflow security audits.",
                    "brew install zizmor or cargo install zizmor --locked",
                )
            })
        });

        let mut out = Vec::with_capacity(8);
        for handle in [h_mise, h_hk, h_pkl, h_ts, h_anti, h_ra, h_fa] {
            if let Ok(check) = handle.join() {
                out.push(check);
            }
        }
        if let Some(handle) = h_zizmor
            && let Ok(check) = handle.join()
        {
            out.push(check);
        }
        out
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HkConfigState {
    Present,
    Missing,
}

fn probe_simple_optional(
    cmd: &str,
    arg: &str,
    root: &Path,
    missing_obs: &str,
    missing_action: &str,
    reinstall_hint: &str,
) -> DoctorCheck {
    match probe_tool_status(cmd, arg, root) {
        ToolProbe::Available(ver) => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        },
        ToolProbe::Broken {
            path,
            exit_code,
            reason,
        } => broken_doctor_check(cmd, &path, exit_code, &reason, reinstall_hint),
        ToolProbe::Missing => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Degraded,
            observation: missing_obs.to_string(),
            action: missing_action.to_string(),
        },
    }
}

fn probe_hk(root: &Path) -> DoctorCheck {
    let config_state = if root.join("hk.pkl").is_file() || root.join(".hk.pkl").is_file() {
        HkConfigState::Present
    } else {
        HkConfigState::Missing
    };
    evaluate_hk_probe_status(probe_tool_status("hk", "--version", root), config_state)
}

fn evaluate_hk_probe_status(probe: ToolProbe, config_state: HkConfigState) -> DoctorCheck {
    let has_hk_pkl = config_state == HkConfigState::Present;
    match probe {
        ToolProbe::Available(ver) => DoctorCheck {
            name: "hk".to_string(),
            level: ProbeLevel::Healthy,
            observation: if has_hk_pkl {
                format!("{ver}; hk.pkl present")
            } else {
                format!("{ver}; no hk.pkl yet (optional)")
            },
            action: String::new(),
        },
        ToolProbe::Broken {
            path,
            exit_code,
            reason,
        } => broken_doctor_check("hk", &path, exit_code, &reason, "brew install hk"),
        ToolProbe::Missing => DoctorCheck {
            name: "hk".to_string(),
            level: ProbeLevel::Degraded,
            observation: if has_hk_pkl {
                "not installed (hk.pkl found in repo)".to_string()
            } else {
                "not installed (optional)".to_string()
            },
            action: "Install `hk` (https://hk.jdx.dev, e.g. `mise use -g hk pkl` or `brew install hk`) and run `unsloppy hooks install --backend hk` for fast parallel git hooks.".to_string(),
        },
    }
}

fn probe_pkl(root: &Path) -> DoctorCheck {
    evaluate_pkl_probe_status(probe_tool_status("pkl", "--version", root))
}

fn evaluate_pkl_probe_status(probe: ToolProbe) -> DoctorCheck {
    match probe {
        ToolProbe::Available(ver) => DoctorCheck {
            name: "pkl".to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        },
        ToolProbe::Broken {
            path,
            exit_code,
            reason,
        } => broken_doctor_check("pkl", &path, exit_code, &reason, "brew install pkl"),
        ToolProbe::Missing => DoctorCheck {
            name: "pkl".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed (optional; used by hk.pkl)".to_string(),
            action: "Install `pkl` (https://pkl-lang.org, e.g. `mise use -g pkl` or `brew install pkl`) to evaluate `hk.pkl` hook configurations.".to_string(),
        },
    }
}

fn probe_mise(root: &Path) -> DoctorCheck {
    match probe_tool_status("mise", "--version", root) {
        ToolProbe::Available(ver) => {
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
        ToolProbe::Broken {
            path,
            exit_code,
            reason,
        } => broken_doctor_check("mise", &path, exit_code, &reason, "brew install mise"),
        ToolProbe::Missing => DoctorCheck {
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
    match probe_tool_status("tokensave", "--version", root) {
        ToolProbe::Available(ver) if root.join(".tokensave").is_dir() => DoctorCheck {
            name: "tokensave".to_string(),
            level: ProbeLevel::Healthy,
            observation: format!("{ver}; project graph initialized (.tokensave/)"),
            action: String::new(),
        },
        ToolProbe::Available(ver) => DoctorCheck {
            name: "tokensave".to_string(),
            level: ProbeLevel::Degraded,
            observation: format!("{ver}; project not indexed yet"),
            action: "Run `tokensave init` to build the local semantic code graph (.tokensave/) and `tokensave install` to wire coding agents.".to_string(),
        },
        ToolProbe::Broken {
            path,
            exit_code,
            reason,
        } => broken_doctor_check(
            "tokensave",
            &path,
            exit_code,
            &reason,
            "cargo install tokensave",
        ),
        ToolProbe::Missing => DoctorCheck {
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
    probe_simple_optional(
        "rust-anything",
        "--version",
        root,
        "not installed",
        "Install `rust-anything` (`cargo install rust-anything` or `npm install -g rust-anything`, then `rust-anything setup`) to record, replay, and gate incremental Rust ports (https://github.com/erkamyaman/rust-anything).",
        "cargo install rust-anything",
    )
}

fn probe_fast_anything(root: &Path) -> DoctorCheck {
    probe_simple_optional(
        "fast-anything",
        "--version",
        root,
        "not installed",
        "Install `fast-anything` (`npm i -g @el4cteo/fast-anything`, then `fast-anything doctor`) to profile hotspots and verify speedup/memory patches (https://github.com/EL4CTEO/fast-anything).",
        "npm i -g @el4cteo/fast-anything",
    )
}

pub(crate) fn merge_with_steps(target: &mut Vec<String>, extra: &[String]) -> Result<(), String> {
    let all = unsloppy_schema::tools::all_deep_check_keys();
    for raw in extra {
        let norm = raw.trim().to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        if norm == "all" {
            for &name in &all {
                if !target.iter().any(|existing| existing == name) {
                    target.push(name.to_string());
                }
            }
            continue;
        }
        let Some(canonical) = unsloppy_schema::tools::resolve_deep_check_key(&norm) else {
            return Err(format!(
                "Unknown `--with` tool '{raw}'. Supported: {}, all.",
                all.join(", ")
            ));
        };
        if !target.iter().any(|existing| existing == canonical) {
            target.push(canonical.to_string());
        }
    }
    Ok(())
}
