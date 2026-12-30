//! Self-management CLI handlers: `install`, `upgrade` (`update`), `uninstall`, and `config`.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::json;
use unsloppy_engine::runner::ApplyMode;
use unsloppy_harnesses::hooks::{HookMode, HookProvider, install_hooks};
use unsloppy_schema::config::load_repo_config_with_sources;
use unsloppy_sys::{Style, Tone, run_command_bounded};

use crate::args::{CliOutput, InstallMethodArg, McpProvider, McpScope};
use crate::cmd_mcp::{McpOp, handle_mcp_mutate_quiet};
use crate::io_out::{write_eyre_suggestion, write_out};

const REPO_SLUG: &str = "MustCodeAl/unsloppy";
const REPO_GIT_URL: &str = "https://github.com/MustCodeAl/unsloppy.git";

/// Detected installation method for the running `unsloppy` binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum InstallMethod {
    Mise,
    Cargo,
    Archive,
}

impl InstallMethod {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Mise => "mise",
            Self::Cargo => "cargo",
            Self::Archive => "archive",
        }
    }
}

/// Detects how `exe_path` was installed (`mise`, `cargo`, or standalone archive binary).
#[must_use]
pub(crate) fn detect_install_method(exe_path: &Path) -> InstallMethod {
    let text = exe_path.to_string_lossy();
    if text.contains("/mise/installs/") || text.contains("/.local/share/mise/") {
        InstallMethod::Mise
    } else if text.contains("/.cargo/bin/") || text.contains("\\.cargo\\bin\\") {
        InstallMethod::Cargo
    } else {
        InstallMethod::Archive
    }
}

fn resolve_method(explicit: InstallMethodArg, exe_path: &Path) -> InstallMethod {
    match explicit {
        InstallMethodArg::Auto => detect_install_method(exe_path),
        InstallMethodArg::Mise => InstallMethod::Mise,
        InstallMethodArg::Cargo => InstallMethod::Cargo,
        InstallMethodArg::Archive => InstallMethod::Archive,
    }
}

fn current_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("unsloppy"))
}

fn parse_version_triple(raw: &str) -> Option<(u64, u64, u64)> {
    let clean = raw.trim().trim_start_matches('v');
    let core = clean.split(['-', '+']).next().unwrap_or(clean);
    let mut parts = core.split('.');
    let maj = parts.next()?.parse().ok()?;
    let min = parts.next()?.parse().ok()?;
    let pat = parts.next()?.parse().ok()?;
    Some((maj, min, pat))
}

#[derive(Debug, thiserror::Error)]
enum ReleaseLookupError {
    #[error("{0}")]
    Command(String),
    #[error("Failed checking latest release from {url}: {stderr}")]
    HttpFailed { url: String, stderr: String },
    #[error("Invalid GitHub release JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("GitHub release response did not include `tag_name`.")]
    MissingTagName,
}

fn fetch_latest_tag(cwd: &Path) -> Result<String, ReleaseLookupError> {
    if let Ok(out) = run_command_bounded(
        "gh",
        &[
            "release", "view", "-R", REPO_SLUG, "--json", "tagName", "-q", ".tagName",
        ],
        cwd,
        8_000,
    ) && out.exit_code == Some(0)
        && !out.stdout.trim().is_empty()
    {
        return Ok(out.stdout.trim().to_string());
    }
    let api_url = format!("https://api.github.com/repos/{REPO_SLUG}/releases/latest");
    let out = run_command_bounded("curl", &["-fsSL", &api_url], cwd, 10_000)
        .map_err(ReleaseLookupError::Command)?;
    if out.exit_code != Some(0) {
        return Err(ReleaseLookupError::HttpFailed {
            url: api_url,
            stderr: out.stderr.trim().to_string(),
        });
    }
    let val: serde_json::Value = serde_json::from_str(&out.stdout)?;
    val.get("tag_name")
        .and_then(serde_json::Value::as_str)
        .map(ToString::to_string)
        .ok_or(ReleaseLookupError::MissingTagName)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct UpgradeRequest<'a> {
    pub(crate) cwd: &'a Path,
    pub(crate) method_arg: InstallMethodArg,
    pub(crate) target_version: Option<&'a str>,
    pub(crate) check_only: bool,
    pub(crate) force: bool,
    pub(crate) dry_run: bool,
    pub(crate) output: CliOutput,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct UninstallRequest<'a> {
    pub(crate) cwd: &'a Path,
    pub(crate) method_arg: InstallMethodArg,
    pub(crate) remove_mcp: bool,
    pub(crate) all: bool,
    pub(crate) dry_run: bool,
    pub(crate) output: CliOutput,
}

/// Additional setup components selected alongside binary installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InstallExtras {
    BinaryOnly,
    Hooks,
    Mcp,
    HooksAndMcp,
}

impl InstallExtras {
    const fn includes_hooks(self) -> bool {
        matches!(self, Self::Hooks | Self::HooksAndMcp)
    }

    const fn includes_mcp(self) -> bool {
        matches!(self, Self::Mcp | Self::HooksAndMcp)
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct InstallRequest<'a> {
    pub(crate) cwd: &'a Path,
    pub(crate) method: InstallMethodArg,
    pub(crate) version: Option<&'a str>,
    pub(crate) extras: InstallExtras,
    pub(crate) mode: ApplyMode,
    pub(crate) output: CliOutput,
}

/// Easy one-command setup: installs/links the `unsloppy` binary (using `mise`, prebuilt archive, or system `cargo`)
/// and optionally wires hooks and MCP server registration.
pub(crate) fn handle_install(req: InstallRequest<'_>) -> i32 {
    let exe = current_exe();
    let method = match req.method {
        InstallMethodArg::Auto => {
            if run_command_bounded("mise", &["--version"], req.cwd, 3_000)
                .is_ok_and(|o| o.exit_code == Some(0))
            {
                InstallMethod::Mise
            } else {
                InstallMethod::Cargo
            }
        }
        other => resolve_method(other, &exe),
    };
    let spec = match req.version {
        Some(v) => format!("github:{REPO_SLUG}@{v}"),
        None => format!("github:{REPO_SLUG}"),
    };
    let cmd_preview = match method {
        InstallMethod::Mise => vec![
            "mise".to_string(),
            "use".to_string(),
            "-g".to_string(),
            spec,
        ],
        InstallMethod::Cargo => {
            let mut v = vec![
                "cargo".to_string(),
                "install".to_string(),
                "--git".to_string(),
                REPO_GIT_URL.to_string(),
                "--locked".to_string(),
            ];
            if let Some(ver) = req.version {
                v.push("--tag".to_string());
                v.push(ver.to_string());
            }
            v.push("unsloppy-cli".to_string());
            v
        }
        InstallMethod::Archive => vec![
            "sh".to_string(),
            "-c".to_string(),
            format!(
                "curl -fsSL https://raw.githubusercontent.com/{REPO_SLUG}/main/scripts/install.sh | sh"
            ),
        ],
    };

    let mut steps = vec![format!("install binary ({})", cmd_preview.join(" "))];
    let do_hooks = req.extras.includes_hooks();
    let do_mcp = req.extras.includes_mcp();
    if do_hooks {
        steps.push("install verification hooks (all detected clients)".to_string());
    }
    if do_mcp {
        steps.push("register `unsloppy` MCP server (user scope, all clients)".to_string());
    }

    if req.mode == ApplyMode::DryRun {
        if req.output == CliOutput::Json {
            write_out(&format!(
                "{:#}\n",
                json!({ "dry_run": true, "method": method, "steps": steps, "command": cmd_preview })
            ));
        } else {
            let style = Style::stdout();
            write_out(&style.section("unsloppy install (dry-run preview)"));
            for s in &steps {
                write_out(&format!("  - {s}\n"));
            }
        }
        return 0;
    }

    let mut ok = true;
    let mut notes = Vec::new();
    let args: Vec<&str> = cmd_preview.iter().skip(1).map(String::as_str).collect();
    match run_command_bounded(&cmd_preview[0], &args, req.cwd, 300_000) {
        Ok(out) if out.exit_code == Some(0) => {
            notes.push(format!("binary installed via {}", method.as_str()));
        }
        Ok(out) => {
            ok = false;
            notes.push(format!(
                "binary install failed (exit {:?}): {}",
                out.exit_code,
                out.stderr.trim()
            ));
        }
        Err(err) => {
            ok = false;
            notes.push(err);
        }
    }

    if ok && do_hooks {
        match install_hooks(req.cwd, HookProvider::All, HookMode::Apply) {
            Ok(rep) => notes.push(format!("hooks configured ({} targets)", rep.actions.len())),
            Err(err) => {
                ok = false;
                notes.push(format!("hooks install failed: {err}"));
            }
        }
    }
    if ok && do_mcp {
        let code = handle_mcp_mutate_quiet(McpProvider::All, McpScope::User, McpOp::Install);
        if code == 0 {
            notes.push("MCP registered for supported clients".to_string());
        } else {
            notes.push(
                "MCP registration completed with warnings (check `unsloppy mcp status`)"
                    .to_string(),
            );
        }
    }

    if req.output == CliOutput::Json {
        write_out(&format!(
            "{:#}\n",
            json!({ "ok": ok, "method": method, "notes": notes })
        ));
    } else {
        for n in &notes {
            write_out(&format!("  {n}\n"));
        }
    }
    i32::from(!ok)
}

/// Checks for newer releases and upgrades `unsloppy` via its detected install method.
pub(crate) fn handle_upgrade(req: UpgradeRequest<'_>) -> i32 {
    let cwd = req.cwd;
    let method_arg = req.method_arg;
    let target_version = req.target_version;
    let check_only = req.check_only;
    let force = req.force;
    let dry_run = req.dry_run;
    let output = req.output;
    let current = env!("CARGO_PKG_VERSION");
    let exe = current_exe();
    let method = resolve_method(method_arg, &exe);
    let target = match target_version {
        Some(v) => v.to_string(),
        None => match fetch_latest_tag(cwd) {
            Ok(t) => t,
            Err(err) => {
                if output == CliOutput::Json {
                    write_out(&format!(
                        "{:#}\n",
                        json!({ "error": err.to_string(), "current": current })
                    ));
                } else {
                    write_eyre_suggestion(
                        format!("Upgrade check failed: {err}"),
                        "Verify network access or pass an explicit release tag with `--version`.",
                    );
                }
                return 1;
            }
        },
    };
    let update_available = match (parse_version_triple(current), parse_version_triple(&target)) {
        (Some(cur), Some(tgt)) => tgt > cur,
        _ => target.trim_start_matches('v') != current,
    };

    if check_only || (!update_available && !force) {
        if output == CliOutput::Json {
            write_out(&format!(
                "{:#}\n",
                json!({
                    "current": current,
                    "latest": target,
                    "method": method,
                    "update_available": update_available,
                })
            ));
        } else if update_available {
            write_out(&format!(
                "Update available: {current} -> {target} (method: {}). Run `unsloppy upgrade`.\n",
                method.as_str()
            ));
        } else {
            write_out(&format!(
                "unsloppy {current} is up to date (latest: {target}, method: {}).\n",
                method.as_str()
            ));
        }
        return 0;
    }

    let req = InstallRequest {
        cwd,
        method: match method {
            InstallMethod::Mise => InstallMethodArg::Mise,
            InstallMethod::Cargo => InstallMethodArg::Cargo,
            InstallMethod::Archive => InstallMethodArg::Archive,
        },
        version: Some(&target),
        extras: InstallExtras::BinaryOnly,
        mode: if dry_run {
            ApplyMode::DryRun
        } else {
            ApplyMode::Apply
        },
        output,
    };
    handle_install(req)
}

/// Removes the `unsloppy` binary and optionally removes MCP registrations.
pub(crate) fn handle_uninstall(req: UninstallRequest<'_>) -> i32 {
    let cwd = req.cwd;
    let method_arg = req.method_arg;
    let remove_mcp = req.remove_mcp;
    let all = req.all;
    let dry_run = req.dry_run;
    let output = req.output;
    let exe = current_exe();
    let method = resolve_method(method_arg, &exe);
    let mut actions = Vec::new();
    let uninstall_cmd = match method {
        InstallMethod::Mise => Some(vec!["mise", "uninstall", "unsloppy"]),
        InstallMethod::Cargo => Some(vec!["cargo", "uninstall", "unsloppy-cli"]),
        InstallMethod::Archive => None,
    };

    if let Some(ref cmd) = uninstall_cmd {
        actions.push(format!("run `{}`", cmd.join(" ")));
    } else {
        actions.push(format!("remove binary `{}`", exe.display()));
    }
    if remove_mcp || all {
        actions.push("unregister `unsloppy` MCP server (user scope)".to_string());
    }

    if dry_run {
        if output == CliOutput::Json {
            write_out(&format!(
                "{:#}\n",
                json!({ "dry_run": true, "method": method, "actions": actions })
            ));
        } else {
            let style = Style::stdout();
            write_out(&style.section("unsloppy uninstall (dry-run preview)"));
            for a in &actions {
                write_out(&format!("  - {a}\n"));
            }
        }
        return 0;
    }

    let mut ok = true;
    let mut messages = Vec::new();
    if remove_mcp || all {
        let _ = handle_mcp_mutate_quiet(McpProvider::All, McpScope::User, McpOp::Uninstall);
        messages.push("removed `unsloppy` MCP registrations".to_string());
    }
    match uninstall_cmd {
        Some(cmd) => match run_command_bounded(cmd[0], &cmd[1..], cwd, 60_000) {
            Ok(out) if out.exit_code == Some(0) => {
                messages.push(format!("uninstalled via {}", method.as_str()));
            }
            Ok(out) => {
                ok = false;
                messages.push(format!("uninstall failed: {}", out.stderr.trim()));
            }
            Err(err) => {
                ok = false;
                messages.push(err);
            }
        },
        None => match std::fs::remove_file(&exe) {
            Ok(()) => messages.push(format!("removed {}", exe.display())),
            Err(err) => {
                ok = false;
                messages.push(format!("failed removing {}: {err}", exe.display()));
            }
        },
    }

    if output == CliOutput::Json {
        write_out(&format!(
            "{:#}\n",
            json!({ "ok": ok, "method": method, "messages": messages })
        ));
    } else {
        for m in &messages {
            write_out(&format!("  {m}\n"));
        }
    }
    i32::from(!ok)
}

/// Prints the resolved layered configuration (`env`, global config, `mise`, project config, local override).
pub(crate) fn handle_config(cwd: &Path, output: CliOutput) -> i32 {
    let (cfg, sources) = match load_repo_config_with_sources(cwd) {
        Ok(res) => res,
        Err(err) => {
            write_eyre_suggestion(
                format!("Config error: {err}"),
                "Fix syntax or unknown keys in `unsloppy.toml`, or run `unsloppy init --dry-run` to inspect defaults.",
            );
            return 1;
        }
    };
    let languages: Vec<&str> = cfg.languages.iter().map(|l| l.as_str()).collect();
    let payload = json!({
        "sources": sources,
        "resolved": {
            "languages": languages,
            "max_prod_file_lines": cfg.max_prod_file_lines,
            "max_fn_lines": cfg.max_fn_lines,
            "max_dir_files": cfg.max_dir_files,
            "layer_order": cfg.layer_order,
            "crate_order": cfg.crate_order,
            "ts_layer_order": cfg.ts_layer_order,
            "ts_tla_specs": cfg.ts_tla_specs,
            "exclude_dirs": cfg.exclude_dirs,
            "disabled_rules": cfg.disabled_rules,
            "rust_target": cfg.rust_target,
            "rust_deep_checks": cfg.rust_deep_checks,
            "rust_min_coverage_lines": cfg.rust_min_coverage_lines,
            "custom_rules_count": cfg.custom_rules.len(),
        }
    });
    if output == CliOutput::Json {
        write_out(&format!("{payload:#}\n"));
    } else {
        let style = Style::stdout();
        write_out(&style.section("unsloppy resolved configuration"));
        write_out(&format!(
            "{}\n",
            style.paint(Tone::Bold, "Sources (low -> high precedence):")
        ));
        if sources.is_empty() {
            write_out(
                "  (defaults only — no config files, mise settings, or UNSLOPPY_* env vars found)\n",
            );
        } else {
            for src in &sources {
                write_out(&format!("  - {src}\n"));
            }
        }
        write_out(&format!(
            "\nmax_prod_file_lines: {}\nmax_fn_lines: {}\nmax_dir_files: {}\nexcluded_dirs: {}\ndisabled_rules: {}\ncrate_order: {}\nrust_deep_checks: {}\n",
            cfg.max_prod_file_lines,
            cfg.max_fn_lines,
            cfg.max_dir_files,
            if cfg.exclude_dirs.is_empty() {
                "(none)".to_string()
            } else {
                cfg.exclude_dirs.join(", ")
            },
            if cfg.disabled_rules.is_empty() {
                "(none)".to_string()
            } else {
                cfg.disabled_rules.join(", ")
            },
            if cfg.crate_order.is_empty() {
                "(none)".to_string()
            } else {
                cfg.crate_order.join(", ")
            },
            if cfg.rust_deep_checks.is_empty() {
                "(none)".to_string()
            } else {
                cfg.rust_deep_checks.join(", ")
            },
        ));
    }
    0
}
