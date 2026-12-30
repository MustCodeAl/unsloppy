//! CLI handlers for `unsloppy mcp` (`serve`, `print`, `status`, `install`, `uninstall`)
//! backed by the generic `mcp-dock-lib-rs` library (46 AI clients: IDEs, JetBrains, Neovim,
//! editors, terminals, extensions, CLIs, and desktop apps).

use std::collections::BTreeMap;
use std::path::Path;

use mcp_dock_lib_rs::{
    Client, DockAction, Env, InstallPlan, Scope, ServerEntry, Status as DockStatus, StdioSpec,
};
use serde_json::{Value, json};
use unsloppy_engine::pack::LanguagePack;
use unsloppy_sys::{Style, Tone, probe_tool};

use crate::args::{
    CliOutput, McpAction, McpClientFilter, McpDryRun, McpProvider, McpScope, McpTokensaveMode,
    all_help_pages,
};
use crate::io_out::{write_eyre_suggestion, write_out};

/// Whether an MCP mutation installs or removes a registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum McpOp {
    Install,
    Uninstall,
}

pub(crate) fn handle_mcp_action(
    action: &McpAction,
    packs: &'static [&'static dyn LanguagePack],
) -> i32 {
    match *action {
        McpAction::Serve => match unsloppy_mcp::run_stdio_server(packs, all_help_pages()) {
            Ok(()) => 0,
            Err(err) => {
                write_eyre_suggestion(
                    format!("MCP server error: {err}"),
                    "Check stdio transport wiring and inspect client registrations via `unsloppy mcp status`.",
                );
                1
            }
        },
        McpAction::Print { client, tokensave } => handle_mcp_print(client, tokensave),
        McpAction::Status { output } => handle_mcp_status(output),
        McpAction::Install {
            provider,
            scope,
            dry_run,
            output,
        } => handle_mcp_mutate(provider, scope, McpOp::Install, dry_run, output),
        McpAction::Uninstall {
            provider,
            scope,
            dry_run,
            output,
        } => handle_mcp_mutate(provider, scope, McpOp::Uninstall, dry_run, output),
    }
}

/// Quiet helper used by `unsloppy install --mcp` and `unsloppy uninstall --mcp`.
pub(crate) fn handle_mcp_mutate_quiet(provider: McpProvider, scope: McpScope, op: McpOp) -> i32 {
    let Ok(env) = Env::detect() else {
        return 1;
    };
    let entries = unsloppy_entries(McpTokensaveMode::UnsloppyOnly);
    let targets = resolve_targets(provider, &env);
    let plan = InstallPlan {
        env: &env,
        scope: to_dock_scope(scope),
        dry_run: false,
    };
    let names = vec!["unsloppy".to_owned()];
    let action = match op {
        McpOp::Uninstall => DockAction::Uninstall { names: &names },
        McpOp::Install => DockAction::Install {
            entries: &entries,
            force: true,
        },
    };
    let reports: Vec<_> = targets
        .into_iter()
        .map(|client| mcp_dock_lib_rs::execute(&plan, client, &action))
        .collect();
    mcp_dock_lib_rs::exit_code(&reports)
}

fn resolved_exe_path() -> String {
    mcp_dock_lib_rs::registration_binary()
        .ok()
        .and_then(|p| p.to_str().map(ToString::to_string))
        .unwrap_or_else(|| "unsloppy".to_string())
}

fn unsloppy_entries(tokensave: McpTokensaveMode) -> Vec<ServerEntry> {
    let mut entries = vec![ServerEntry {
        name: "unsloppy".to_owned(),
        spec: StdioSpec {
            command: resolved_exe_path(),
            args: vec!["mcp".to_owned()],
            env: BTreeMap::new(),
        },
    }];
    if tokensave == McpTokensaveMode::WithTokensave {
        entries.push(ServerEntry {
            name: "tokensave".to_owned(),
            spec: StdioSpec {
                command: "tokensave".to_owned(),
                args: vec!["serve".to_owned()],
                env: BTreeMap::new(),
            },
        });
    }
    entries
}

const fn to_dock_scope(scope: McpScope) -> Scope {
    match scope {
        McpScope::User => Scope::User,
        McpScope::Project | McpScope::Local => Scope::Project,
    }
}

fn resolve_targets(provider: McpProvider, env: &Env) -> Vec<Client> {
    match provider {
        McpProvider::Claude => vec![Client::ClaudeCode],
        McpProvider::Codex => vec![Client::Codex],
        McpProvider::Cursor => vec![Client::Cursor],
        McpProvider::Antigravity => vec![Client::Antigravity],
        McpProvider::All => Client::ALL
            .into_iter()
            .filter(|c| c.detected(env))
            .collect(),
    }
}

fn write_client_header(client: Client) {
    let paths = match Env::detect() {
        Ok(env) => match (client.user_path(&env), client.project_path(&env)) {
            (Some(u), Some(p)) => format!(" ({} | {})", u.display(), p.display()),
            (Some(u), None) => format!(" ({})", u.display()),
            (None, Some(p)) => format!(" ({})", p.display()),
            (None, None) => String::new(),
        },
        Err(_) => String::new(),
    };
    write_out(&format!("# {}{paths}\n", client.title()));
}

fn handle_mcp_print(client: McpClientFilter, tokensave: McpTokensaveMode) -> i32 {
    let entries = unsloppy_entries(tokensave);
    match client {
        McpClientFilter::Claude => {
            write_client_header(Client::ClaudeCode);
            write_out(&mcp_dock_lib_rs::render_snippet(
                Client::ClaudeCode,
                &entries,
            ));
        }
        McpClientFilter::Cursor => {
            write_client_header(Client::Cursor);
            write_out(&mcp_dock_lib_rs::render_snippet(Client::Cursor, &entries));
        }
        McpClientFilter::Antigravity => {
            write_client_header(Client::Antigravity);
            write_out(&mcp_dock_lib_rs::render_snippet(
                Client::Antigravity,
                &entries,
            ));
        }
        McpClientFilter::Codex => {
            write_client_header(Client::Codex);
            write_out(&mcp_dock_lib_rs::render_snippet(Client::Codex, &entries));
        }
        McpClientFilter::All => {
            for target in [
                Client::Antigravity,
                Client::ClaudeCode,
                Client::Codex,
                Client::Cursor,
                Client::Jetbrains,
                Client::McphubNvim,
                Client::Raycast,
                Client::Vscode,
                Client::Windsurf,
                Client::Zed,
            ] {
                write_client_header(target);
                write_out(&mcp_dock_lib_rs::render_snippet(target, &entries));
                write_out("\n");
            }
        }
    }
    0
}

fn handle_mcp_status(output: CliOutput) -> i32 {
    let cwd = Path::new(".");
    let style = Style::stdout();
    let entries = unsloppy_entries(McpTokensaveMode::UnsloppyOnly);
    let mut rows = Vec::new();
    let mut text = style.section("MCP Registration Status");

    match Env::detect() {
        Ok(env) => {
            let plan = InstallPlan {
                env: &env,
                scope: Scope::User,
                dry_run: true,
            };
            let detected: Vec<Client> = Client::ALL
                .into_iter()
                .filter(|c| c.detected(&env))
                .collect();
            for status in mcp_dock_lib_rs::inspect_all(&plan, &detected, &entries) {
                let (state, detail) = if let Some(err) = status.error {
                    ("error", err)
                } else if let Some(entry) = status.entries.first() {
                    match entry.state {
                        mcp_dock_lib_rs::EntryState::Registered => (
                            "registered",
                            status.config_path.map_or_else(
                                || "configured".to_owned(),
                                |p| p.display().to_string(),
                            ),
                        ),
                        mcp_dock_lib_rs::EntryState::Drifted => (
                            "drifted",
                            format!(
                                "entry differs from current binary (run `unsloppy mcp install --provider {}`)",
                                status.id
                            ),
                        ),
                        mcp_dock_lib_rs::EntryState::NotRegistered => {
                            ("not-registered", "not registered".to_owned())
                        }
                    }
                } else {
                    ("unknown", String::new())
                };
                push_status_row(&mut text, &mut rows, style, status.id, state, &detail);
            }
        }
        Err(err) => {
            push_status_row(
                &mut text,
                &mut rows,
                style,
                "mcp-dock-lib-rs",
                "error",
                &err.to_string(),
            );
        }
    }

    let (ts_state, ts_detail) = check_tokensave_status(cwd);
    push_status_row(
        &mut text,
        &mut rows,
        style,
        "tokensave",
        ts_state,
        &ts_detail,
    );

    if output == CliOutput::Json {
        let obj = json!({ "providers": rows });
        write_out(&format!("{obj:#}\n"));
    } else {
        write_out(&text);
    }
    0
}

fn push_status_row(
    text: &mut String,
    rows: &mut Vec<Value>,
    style: Style,
    provider: &str,
    state: &str,
    detail: &str,
) {
    let badge = match state {
        "registered" | "ready" => style.paint(Tone::GreenBold, &format!("{state:<14}")),
        "not-registered" | "unindexed" | "drifted" => {
            style.paint(Tone::Yellow, &format!("{state:<14}"))
        }
        "error" => style.paint(Tone::RedBold, &format!("{state:<14}")),
        _ => style.paint(Tone::Dim, &format!("{state:<14}")),
    };
    text.push_str(&format!(
        "  {:<16} {badge}  {}\n",
        style.paint(Tone::Bold, provider),
        style.paint(Tone::Dim, detail)
    ));
    rows.push(json!({
        "provider": provider,
        "status": state,
        "detail": detail,
    }));
}

fn check_tokensave_status(cwd: &Path) -> (&'static str, String) {
    match probe_tool("tokensave", "--version", cwd) {
        Some(ver) if cwd.join(".tokensave").is_dir() => (
            "ready",
            format!("{ver}; local code graph initialized (.tokensave/)"),
        ),
        Some(ver) => (
            "unindexed",
            format!("{ver}; run `tokensave init` to index this workspace"),
        ),
        None => (
            "not-installed",
            "install via `cargo install tokensave` for local semantic code-graph MCP tools"
                .to_string(),
        ),
    }
}

fn handle_mcp_mutate(
    provider: McpProvider,
    scope: McpScope,
    op: McpOp,
    dry_run: McpDryRun,
    output: CliOutput,
) -> i32 {
    let env = match Env::detect() {
        Ok(env) => env,
        Err(err) => {
            write_eyre_suggestion(
                format!("MCP environment error: {err}"),
                "Verify `HOME` / `XDG_CONFIG_HOME` environment variables and run `unsloppy mcp status`.",
            );
            return 1;
        }
    };
    let entries = unsloppy_entries(McpTokensaveMode::UnsloppyOnly);
    let targets = resolve_targets(provider, &env);
    let plan = InstallPlan {
        env: &env,
        scope: to_dock_scope(scope),
        dry_run: dry_run == McpDryRun::DryRun,
    };
    let names = vec!["unsloppy".to_owned()];
    let action = match op {
        McpOp::Uninstall => DockAction::Uninstall { names: &names },
        McpOp::Install => DockAction::Install {
            entries: &entries,
            force: true,
        },
    };
    let style = Style::stdout();
    let mut results = Vec::new();
    let mut text = String::new();
    let mut reports = Vec::with_capacity(targets.len());

    for client in targets {
        let report = mcp_dock_lib_rs::execute(&plan, client, &action);
        let (status_label, detail) = if let Some(problem) = &report.problem {
            match problem {
                mcp_dock_lib_rs::Problem::Refused { reason, .. } => ("skipped", reason.clone()),
                mcp_dock_lib_rs::Problem::Failed(reason) => ("failed", reason.clone()),
            }
        } else if let Some(entry) = report.entries.first() {
            let word = match entry.status {
                DockStatus::Added => "added",
                DockStatus::Replaced => "replaced",
                DockStatus::Unchanged => "unchanged",
                DockStatus::Conflict => "conflict",
                DockStatus::Removed => "removed",
                DockStatus::Absent => "absent",
            };
            let loc = if report.location.is_empty() {
                word.to_owned()
            } else {
                format!("{word} ({})", report.location)
            };
            (
                if dry_run == McpDryRun::DryRun {
                    "dry-run"
                } else {
                    "ok"
                },
                loc,
            )
        } else {
            ("ok", report.location.clone())
        };
        let badge = match status_label {
            "ok" => style.paint(Tone::GreenBold, "[ok]"),
            "dry-run" => style.paint(Tone::CyanBold, "[dry-run]"),
            "skipped" => style.paint(Tone::Yellow, "[skipped]"),
            _ => style.paint(Tone::RedBold, "[failed]"),
        };
        text.push_str(&format!(
            "{badge} {}: {detail}\n",
            style.paint(Tone::Bold, report.client.id())
        ));
        for warn in &report.warnings {
            text.push_str(&format!("      note: {warn}\n"));
        }
        results.push(json!({
            "provider": report.client.id(),
            "status": status_label,
            "location": report.location,
            "detail": detail,
            "warnings": report.warnings,
        }));
        reports.push(report);
    }

    if output == CliOutput::Json {
        let obj = json!({
            "dry_run": dry_run == McpDryRun::DryRun,
            "results": results,
        });
        write_out(&format!("{obj:#}\n"));
    } else {
        write_out(&text);
    }
    mcp_dock_lib_rs::exit_code(&reports)
}
