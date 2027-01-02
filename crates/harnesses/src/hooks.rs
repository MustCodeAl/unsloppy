//! Deterministic, idempotent hook installer for Claude Code, Codex, Cursor, Antigravity, Git, and `hk`.

use std::fs;
use std::path::Path;

use serde_json::{Map, Value, json};
use unsloppy_sys::atomic_write;

use crate::hooks_hk::install_hk_hooks;
pub use crate::hooks_types::{HookAction, HookInstallReport, HookMode, HookProvider, HooksBackend};

/// Installs or previews `unsloppy` verification hooks using the default [`HooksBackend::Git`] backend.
///
/// # Errors
/// Returns a descriptive error if an existing JSON config cannot be parsed or if writing fails.
pub fn install_hooks(
    root: &Path,
    provider: HookProvider,
    mode: HookMode,
) -> Result<HookInstallReport, String> {
    let backend = match provider {
        HookProvider::Hk => HooksBackend::Hk,
        _ => HooksBackend::Git,
    };
    install_hooks_with_backend(root, provider, backend, mode)
}

/// Installs, verifies (`HookMode::Check`), or previews (`HookMode::DryRun`) verification hooks
/// across selected AI clients and the chosen [`HooksBackend`] (`git`, `hk`, or `both`).
///
/// # Errors
/// Returns a descriptive error if an existing hook file cannot be read/parsed or if writing fails.
pub fn install_hooks_with_backend(
    root: &Path,
    provider: HookProvider,
    backend: HooksBackend,
    mode: HookMode,
) -> Result<HookInstallReport, String> {
    let mut actions = Vec::new();
    match provider {
        HookProvider::All => {
            actions.push(install_claude(root, mode)?);
            actions.push(install_codex(root, mode)?);
            actions.push(install_cursor(root, mode)?);
            actions.push(install_antigravity(root, mode)?);
            append_repo_hook_actions(root, backend, mode, &mut actions)?;
        }
        HookProvider::Claude => actions.push(install_claude(root, mode)?),
        HookProvider::Codex => actions.push(install_codex(root, mode)?),
        HookProvider::Cursor => actions.push(install_cursor(root, mode)?),
        HookProvider::Antigravity => actions.push(install_antigravity(root, mode)?),
        HookProvider::Git => append_repo_hook_actions(root, backend, mode, &mut actions)?,
        HookProvider::Hk => actions.push(install_hk_hooks(root, mode)?),
    }

    let in_sync = match mode {
        HookMode::Apply => true,
        HookMode::DryRun | HookMode::Check => actions
            .iter()
            .all(|a| a.status == "unchanged" || a.status == "skipped"),
    };

    Ok(HookInstallReport {
        dry_run: mode != HookMode::Apply,
        in_sync,
        backend: backend.as_str().to_string(),
        actions,
    })
}

fn append_repo_hook_actions(
    root: &Path,
    backend: HooksBackend,
    mode: HookMode,
    actions: &mut Vec<HookAction>,
) -> Result<(), String> {
    match backend {
        HooksBackend::Git => actions.push(install_git_pre_commit(root, mode)?),
        HooksBackend::Hk => actions.push(install_hk_hooks(root, mode)?),
        HooksBackend::Both => {
            actions.push(install_git_pre_commit(root, mode)?);
            actions.push(install_hk_hooks(root, mode)?);
        }
    }
    Ok(())
}

fn install_claude(root: &Path, mode: HookMode) -> Result<HookAction, String> {
    install_json_hook(
        root,
        "claude",
        ".claude/settings.json",
        &claude_hooks_patch(),
        "PostToolUse + SubagentStop + Stop -> unsloppy check --changed",
        mode,
    )
}

fn install_codex(root: &Path, mode: HookMode) -> Result<HookAction, String> {
    install_json_hook(
        root,
        "codex",
        ".codex/hooks.json",
        &codex_hooks_patch(),
        "after_file_edit + on_stop -> unsloppy check --changed",
        mode,
    )
}

fn install_cursor(root: &Path, mode: HookMode) -> Result<HookAction, String> {
    install_json_hook(
        root,
        "cursor",
        ".cursor/hooks.json",
        &cursor_hooks_patch(),
        "afterFileEdit + stop -> unsloppy check --changed",
        mode,
    )
}

fn install_antigravity(root: &Path, mode: HookMode) -> Result<HookAction, String> {
    install_json_hook(
        root,
        "antigravity",
        ".agents/hooks.json",
        &antigravity_hooks_patch(),
        "unsloppy-guard: SessionStart + PostToolUse + Stop -> unsloppy check --changed --strict",
        mode,
    )
}

fn install_json_hook(
    root: &Path,
    provider: &str,
    rel_path: &str,
    patch: &Value,
    detail: &str,
    mode: HookMode,
) -> Result<HookAction, String> {
    let full = root.join(rel_path);
    let existed = full.is_file();
    let existing_raw = if existed {
        Some(fs::read_to_string(&full).map_err(|err| {
            format!(
                "Failed reading existing hook file '{}': {err}.",
                full.display()
            )
        })?)
    } else {
        None
    };

    let mut merged = match &existing_raw {
        Some(raw) if !raw.trim().is_empty() => serde_json::from_str::<Value>(raw).map_err(|err| {
            format!(
                "Existing hook file '{}' is not valid JSON ({err}); fix it before running `unsloppy hooks install`.",
                full.display()
            )
        })?,
        _ => Value::Object(Map::new()),
    };

    merge_json_object(&mut merged, patch);
    let rendered = format!(
        "{}\n",
        serde_json::to_string_pretty(&merged).map_err(|err| format!("JSON encode error: {err}"))?
    );

    if existing_raw.as_deref() == Some(rendered.as_str()) {
        return Ok(HookAction {
            provider: provider.to_string(),
            path: rel_path.to_string(),
            status: "unchanged".to_string(),
            detail: detail.to_string(),
        });
    }

    match mode {
        HookMode::DryRun => {
            return Ok(HookAction {
                provider: provider.to_string(),
                path: rel_path.to_string(),
                status: "planned".to_string(),
                detail: detail.to_string(),
            });
        }
        HookMode::Check => {
            return Ok(HookAction {
                provider: provider.to_string(),
                path: rel_path.to_string(),
                status: "drift".to_string(),
                detail: detail.to_string(),
            });
        }
        HookMode::Apply => {}
    }

    atomic_write(&full, rendered.as_bytes())
        .map_err(|err| format!("Failed writing hook config '{}': {err}.", full.display()))?;

    Ok(HookAction {
        provider: provider.to_string(),
        path: rel_path.to_string(),
        status: if existed { "updated" } else { "created" }.to_string(),
        detail: detail.to_string(),
    })
}

fn install_git_pre_commit(root: &Path, mode: HookMode) -> Result<HookAction, String> {
    let git_dir = root.join(".git");
    let rel_path = ".git/hooks/pre-commit";
    if !git_dir.is_dir() {
        return Ok(HookAction {
            provider: "git".to_string(),
            path: rel_path.to_string(),
            status: "skipped".to_string(),
            detail: "No .git directory found in repository root.".to_string(),
        });
    }

    let full = root.join(rel_path);
    let existed = full.is_file();
    if existed && fs::read_to_string(&full).is_ok_and(|raw| raw.contains("unsloppy check")) {
        return Ok(HookAction {
            provider: "git".to_string(),
            path: rel_path.to_string(),
            status: "unchanged".to_string(),
            detail: "Git pre-commit hook already invokes `unsloppy check`.".to_string(),
        });
    }

    match mode {
        HookMode::DryRun => {
            return Ok(HookAction {
                provider: "git".to_string(),
                path: rel_path.to_string(),
                status: "planned".to_string(),
                detail: "pre-commit -> unsloppy check --changed --strict".to_string(),
            });
        }
        HookMode::Check => {
            return Ok(HookAction {
                provider: "git".to_string(),
                path: rel_path.to_string(),
                status: "drift".to_string(),
                detail: "pre-commit hook missing `unsloppy check` invocation".to_string(),
            });
        }
        HookMode::Apply => {}
    }

    let script = if existed {
        let existing = fs::read_to_string(&full).map_err(|err| {
            format!(
                "Failed reading existing git pre-commit hook '{}': {err}.",
                full.display()
            )
        })?;
        let sep = if existing.ends_with('\n') { "" } else { "\n" };
        format!("{existing}{sep}unsloppy check --changed --strict\n")
    } else {
        "#!/usr/bin/env sh\nset -e\nunsloppy check --changed --strict\n".to_string()
    };
    atomic_write(&full, script.as_bytes()).map_err(|err| {
        format!(
            "Failed writing git pre-commit hook '{}': {err}.",
            full.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&full, perms).map_err(|err| {
            format!(
                "Failed marking git hook executable '{}': {err}.",
                full.display()
            )
        })?;
    }

    Ok(HookAction {
        provider: "git".to_string(),
        path: rel_path.to_string(),
        status: if existed { "updated" } else { "created" }.to_string(),
        detail: "pre-commit -> unsloppy check --changed --strict".to_string(),
    })
}

fn merge_json_object(target: &mut Value, patch: &Value) {
    let (Some(dst), Some(src)) = (target.as_object_mut(), patch.as_object()) else {
        *target = patch.clone();
        return;
    };
    for (key, val) in src {
        if let Some(existing) = dst.get_mut(key)
            && existing.is_object()
            && val.is_object()
        {
            merge_json_object(existing, val);
        } else {
            dst.insert(key.clone(), val.clone());
        }
    }
}

fn claude_hooks_patch() -> Value {
    json!({
        "hooks": {
            "PostToolUse": [
                {
                    "matcher": "Edit|Write|MultiEdit",
                    "hooks": [{ "type": "command", "command": "unsloppy check --changed" }]
                }
            ],
            "SubagentStop": [
                { "hooks": [{ "type": "command", "command": "unsloppy check --changed" }] }
            ],
            "Stop": [
                { "hooks": [{ "type": "command", "command": "unsloppy check --changed --strict" }] }
            ]
        }
    })
}

fn codex_hooks_patch() -> Value {
    json!({
        "version": 1,
        "hooks": {
            "after_file_edit": [{ "command": "unsloppy check --changed" }],
            "on_stop": [{ "command": "unsloppy check --changed --strict" }]
        }
    })
}

fn cursor_hooks_patch() -> Value {
    json!({
        "version": 1,
        "hooks": {
            "afterFileEdit": [{ "command": "unsloppy check --changed" }],
            "stop": [{ "command": "unsloppy check --changed --strict" }]
        }
    })
}

fn antigravity_hooks_patch() -> Value {
    json!({
        "unsloppy-guard": {
            "enabled": true,
            "SessionStart": [{
                "type": "command",
                "command": r#"sh -c 'if [ -f .unsloppy/crate-context.md ]; then printf "{\"injectSteps\":[{\"userMessage\":\"Read .unsloppy/crate-context.md before editing Rust crates.\"}]}\n"; else printf "{}\n"; fi'"#,
                "timeout": 5
            }],
            "PostToolUse": [{
                "matcher": "edit_file|write_file|replace_file_content|multi_replace_file_content",
                "hooks": [{
                    "type": "command",
                    "command": "sh -c 'unsloppy check --changed >/dev/null 2>&1 || true; printf \"{}\\n\"'",
                    "timeout": 15
                }]
            }],
            "Stop": [{
                "type": "command",
                "command": "sh -c 'if unsloppy check --changed --strict >/dev/null 2>&1; then printf \"{}\\n\"; else printf \"{\\\"decision\\\":\\\"continue\\\",\\\"reason\\\":\\\"unsloppy check --changed --strict failed; fix findings before finishing.\\\"}\\n\"; fi'",
                "timeout": 30
            }]
        }
    })
}
