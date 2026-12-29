//! Deterministic generator and drift checker for Antigravity, Claude Code, Codex, and Cursor plugin trees.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Serialize;
use serde_json::{Map, Value, json};
use unsloppy_sys::atomic_write;

use crate::catalog::{AGENTS, ANTIGRAVITY_DASHBOARD_HTML, EVAL_RUBRIC_MD, PRINCIPLES_MD, SKILLS};

/// Whether `sync_harnesses` writes missing/updated files or checks without touching disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncMode {
    /// Atomically write any missing or outdated harness files.
    Write,
    /// Read-only verification failing if any generated file drifted from `ai/`.
    Check,
}

/// Summary returned by `sync_harnesses`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncReport {
    /// True when every generated file matches the canonical `ai/` source.
    pub in_sync: bool,
    /// Total number of managed files rendered across all 4 harnesses.
    pub total_files: usize,
    /// Relative paths created or updated (non-empty only in `SyncMode::Write`).
    pub written: Vec<String>,
    /// Relative paths whose on-disk contents differed from canonical expectations (non-empty in `SyncMode::Check`).
    pub drifted: Vec<String>,
    /// Count of files already identical on disk.
    pub unchanged: usize,
}

impl SyncReport {
    /// Serializes this harness sync report into a typed JSON object.
    #[must_use]
    pub fn to_json_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// Generates or drift-checks plugin manifests, Antigravity rules/hooks/assets, skills, Codex policies, and agents under `out_root`.
///
/// # Errors
/// Returns a self-explanatory error if filesystem writes fail or if stale files exist.
pub fn sync_harnesses(out_root: &Path, mode: SyncMode) -> Result<SyncReport, String> {
    let expected = build_expected_files();
    let total_files = expected.len();
    let mut written = Vec::new();
    let mut drifted = Vec::new();
    let mut unchanged = 0usize;

    for (rel_path, content) in expected {
        let full = out_root.join(&rel_path);
        let matches = fs::read_to_string(&full).is_ok_and(|disk| disk == content);
        if matches {
            unchanged += 1;
            continue;
        }
        match mode {
            SyncMode::Check => drifted.push(rel_path),
            SyncMode::Write => {
                atomic_write(&full, content.as_bytes()).map_err(|err| {
                    format!(
                        "Failed writing generated harness file '{}': {err}.",
                        full.display()
                    )
                })?;
                if rel_path.starts_with("scripts/") && rel_path.ends_with(".sh") {
                    mark_executable(&full)?;
                }
                written.push(rel_path);
            }
        }
    }

    let extra_stale = find_stale_openai_yaml(out_root);
    for stale_rel in extra_stale {
        if mode == SyncMode::Check {
            drifted.push(stale_rel);
        } else {
            let full = out_root.join(&stale_rel);
            let _ = fs::remove_file(&full);
            written.push(format!("{stale_rel} (removed)"));
        }
    }

    Ok(SyncReport {
        in_sync: drifted.is_empty(),
        total_files,
        written,
        drifted,
        unchanged,
    })
}

fn mark_executable(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(path, perms).map_err(|err| {
            format!(
                "Failed marking generated script executable '{}': {err}.",
                path.display()
            )
        })?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn build_expected_files() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let agy_manifest = render_antigravity_manifest();
    map.insert(
        ".antigravity-plugin/plugin.json".to_string(),
        agy_manifest.clone(),
    );
    map.insert("plugin.json".to_string(), agy_manifest);
    map.insert("assets/logo.svg".to_string(), UNSLOPPY_LOGO_SVG.to_string());
    map.insert(
        "ui/unsloppy-workbench.html".to_string(),
        ANTIGRAVITY_DASHBOARD_HTML.to_string(),
    );
    map.insert("mcp_config.json".to_string(), render_mcp_manifest());
    map.insert("hooks.json".to_string(), render_antigravity_plugin_hooks());
    map.insert(
        "scripts/antigravity-hook.sh".to_string(),
        ANTIGRAVITY_HOOK_SCRIPT.to_string(),
    );
    map.insert(
        "rules/AGENTS.md".to_string(),
        ANTIGRAVITY_PLUGIN_AGENTS_RULE.to_string(),
    );
    map.insert(
        "rules/rust-guardrails.md".to_string(),
        ANTIGRAVITY_RUST_RULE.to_string(),
    );
    map.insert(
        "rules/go-ts-guardrails.md".to_string(),
        ANTIGRAVITY_GO_TS_RULE.to_string(),
    );
    map.insert(
        ".agents/rules/unsloppy-guardrails.md".to_string(),
        ANTIGRAVITY_GUARDRAILS_RULE.to_string(),
    );
    map.insert(
        ".agents/skills.json".to_string(),
        render_antigravity_discovery_manifest("../skills"),
    );
    map.insert(
        ".agents/agents.json".to_string(),
        render_antigravity_discovery_manifest("../agents"),
    );
    map.insert(
        ".claude-plugin/plugin.json".to_string(),
        render_claude_manifest(),
    );
    map.insert(
        ".codex-plugin/plugin.json".to_string(),
        render_codex_manifest(),
    );
    map.insert(
        ".cursor-plugin/plugin.json".to_string(),
        render_cursor_manifest(),
    );
    map.insert(".mcp.json".to_string(), render_mcp_manifest());

    for skill in SKILLS {
        map.insert(
            format!("skills/{}/SKILL.md", skill.slug),
            skill.markdown.to_string(),
        );
        if skill.disable_model_invocation {
            map.insert(
                format!("skills/{}/agents/openai.yaml", skill.slug),
                "policy:\n  allow_implicit_invocation: false\n".to_string(),
            );
        }
    }

    for agent in AGENTS {
        map.insert(
            format!("agents/{}.md", agent.slug),
            agent.markdown.to_string(),
        );
    }

    map.insert(
        "skills/unsloppy-workflow/references/principles.md".to_string(),
        PRINCIPLES_MD.to_string(),
    );
    map.insert(
        "skills/unsloppy-workflow/references/eval-rubric.md".to_string(),
        EVAL_RUBRIC_MD.to_string(),
    );

    map
}

fn find_stale_openai_yaml(out_root: &Path) -> Vec<String> {
    let mut stale = Vec::new();
    for skill in SKILLS {
        if skill.disable_model_invocation {
            continue;
        }
        let rel = format!("skills/{}/agents/openai.yaml", skill.slug);
        if out_root.join(&rel).is_file() {
            stale.push(rel);
        }
    }
    stale
}

fn render_antigravity_manifest() -> String {
    let mut m = common_manifest_fields();
    m.insert(
        "$schema".to_string(),
        json!("https://antigravity.google/schemas/v1/plugin.json"),
    );
    m.insert("displayName".to_string(), json!("unsloppy"));
    m.insert("logo".to_string(), json!("assets/logo.svg"));
    m.insert(
        "suggestedPrompts".to_string(),
        json!([
            "Run unsloppy doctor and unsloppy check --changed --strict --format agent --verbose on this workspace",
            "Audit crate dependencies and module layering with unsloppy dsm and unsloppy deps",
            "Generate .unsloppy/crate-context.md and run the post-build verification gate"
        ]),
    );
    m.insert(
        "author".to_string(),
        json!({
            "name": "MustCodeAl",
            "url": "https://github.com/MustCodeAl"
        }),
    );
    m.insert(
        "homepage".to_string(),
        json!("https://github.com/MustCodeAl/unsloppy"),
    );
    m.insert(
        "repository".to_string(),
        json!("https://github.com/MustCodeAl/unsloppy"),
    );
    let root = Value::Object(m);
    format!("{root:#}\n")
}

fn render_antigravity_plugin_hooks() -> String {
    let root = json!({
        "unsloppy-guard": {
            "enabled": true,
            "SessionStart": [
                {
                    "type": "command",
                    "command": "./scripts/antigravity-hook.sh session-start",
                    "timeout": 5
                }
            ],
            "PostToolUse": [
                {
                    "matcher": "edit_file|write_file|replace_file_content|multi_replace_file_content",
                    "hooks": [
                        {
                            "type": "command",
                            "command": "./scripts/antigravity-hook.sh post-edit",
                            "timeout": 15
                        }
                    ]
                }
            ],
            "Stop": [
                {
                    "type": "command",
                    "command": "./scripts/antigravity-hook.sh stop",
                    "timeout": 30
                }
            ]
        }
    });
    format!("{root:#}\n")
}

fn render_antigravity_discovery_manifest(rel_target: &str) -> String {
    let root = json!({
        "entries": [
            {
                "path": rel_target
            }
        ]
    });
    format!("{root:#}\n")
}

fn render_claude_manifest() -> String {
    let mut m = common_manifest_fields();
    m.insert(
        "$schema".to_string(),
        json!("https://json.schemastore.org/claude-code-plugin-manifest.json"),
    );
    m.insert("displayName".to_string(), json!("unsloppy"));
    m.insert("skills".to_string(), json!("./skills/"));
    m.insert("agents".to_string(), json!("./agents/"));
    m.insert("mcpServers".to_string(), json!("./.mcp.json"));
    m.insert("hooks".to_string(), json!("./.claude/settings.json"));
    let root = Value::Object(m);
    format!("{root:#}\n")
}

fn render_codex_manifest() -> String {
    let mut m = common_manifest_fields();
    m.insert("displayName".to_string(), json!("unsloppy"));
    m.insert("skills".to_string(), json!("./skills/"));
    m.insert("agents".to_string(), json!("./agents/"));
    m.insert("mcpServers".to_string(), json!("./.mcp.json"));
    m.insert("hooks".to_string(), json!("./.codex/hooks.json"));
    let root = Value::Object(m);
    format!("{root:#}\n")
}

fn render_cursor_manifest() -> String {
    let mut m = common_manifest_fields();
    m.insert("displayName".to_string(), json!("unsloppy"));
    m.insert("skills".to_string(), json!("./skills/"));
    m.insert("agents".to_string(), json!("./agents/"));
    m.insert("mcpServers".to_string(), json!("./.mcp.json"));
    m.insert("hooks".to_string(), json!("./.cursor/hooks.json"));
    let root = Value::Object(m);
    format!("{root:#}\n")
}

fn render_mcp_manifest() -> String {
    let root = json!({
        "mcpServers": {
            "unsloppy": {
                "command": "unsloppy",
                "args": ["mcp"]
            }
        }
    });
    format!("{root:#}\n")
}

fn common_manifest_fields() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("name".to_string(), json!("unsloppy"));
    m.insert("version".to_string(), json!(env!("CARGO_PKG_VERSION")));
    m.insert(
        "description".to_string(),
        json!("Fast multi-language static verification, workspace layering, optional external companion orchestration, and honest receipts for Rust, Go, and TypeScript."),
    );
    m.insert("license".to_string(), json!("MIT"));
    m.insert(
        "keywords".to_string(),
        json!([
            "unsloppy",
            "rust",
            "go",
            "typescript",
            "verification",
            "linting",
            "mcp",
            "receipts"
        ]),
    );
    m
}

const UNSLOPPY_LOGO_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 128 128" fill="none">
  <rect x="8" y="8" width="112" height="112" rx="18" fill="#111214" stroke="#0EA5E9" stroke-width="4"/>
  <path d="M36 38V70C36 84 48 92 64 92C80 92 92 84 92 70V38" stroke="#E2E8F0" stroke-width="10" stroke-linecap="round"/>
  <path d="M48 64L60 76L84 48" stroke="#22C55E" stroke-width="9" stroke-linecap="round" stroke-linejoin="round"/>
</svg>
"##;

const ANTIGRAVITY_HOOK_SCRIPT: &str = r#"#!/usr/bin/env sh
set -eu
MODE="${1:-stop}"
INPUT="$(cat 2>/dev/null || true)"
TARGET_CWD="$(printf '%s' "$INPUT" | sed -n 's/.*"cwd"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
if [ -n "$TARGET_CWD" ] && [ -d "$TARGET_CWD" ]; then
  cd "$TARGET_CWD"
fi
if ! command -v unsloppy >/dev/null 2>&1; then
  printf '{}\n'
  exit 0
fi
case "$MODE" in
  session-start|SessionStart)
    if [ -f ".unsloppy/crate-context.md" ]; then
      printf '{"injectSteps":[{"userMessage":"unsloppy workspace context is ready at .unsloppy/crate-context.md. Prefer unsloppy_check/unsloppy_dsm MCP tools and keep parallel subagents read-only for receipts."}]}\n'
    else
      printf '{}\n'
    fi
    ;;
  post-edit|PostToolUse)
    unsloppy check --changed >/dev/null 2>&1 || true
    printf '{}\n'
    ;;
  stop|Stop)
    if unsloppy check --changed --strict --format agent --verbose >/dev/null 2>&1; then
      printf '{}\n'
    else
      printf '{"decision":"continue","reason":"unsloppy check --changed --strict --format agent --verbose reported findings. Run unsloppy check --changed --strict --format agent --verbose (or unsloppy_check) and fix errors before finishing."}\n'
    fi
    ;;
  *)
    printf '{}\n'
    ;;
esac
"#;

const ANTIGRAVITY_PLUGIN_AGENTS_RULE: &str = "\
# `unsloppy` Engineering & Swarm Guardrails

1. **Explore via `tokensave` when available**: Before scanning large directories with repeated reads, prefer `tokensave_context`, `tokensave_search`, `tokensave_callers`, and `tokensave_impact` over MCP to keep context tight.
2. **Verify after every edit**: Run `unsloppy check --changed --strict --format agent --verbose` (or call the `unsloppy_check` MCP tool) before claiming code is clean.
3. **Require honest build receipts**: Before concluding a task, run `unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json` (or `unsloppy_gate` MCP). Never hide or misrepresent `DEGRADED` or `TAINTED` verdicts.
4. **Human-only waivers**: Never add ad-hoc `#[allow(...)]` or silence rules without a technical invariant; formal waivers belong strictly to human operators via `unsloppy waive`.
5. **Subagents, swarms & dynamic workflows**: Keep parallel subagent/swarm workers read-only for receipts (use `unsloppy_check`, `unsloppy_dsm`, `unsloppy_deps`, `unsloppy_crate_context`, or delegate to `unsloppy-auditor`). Run `unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json` once in the orchestrator after worker edits land.
6. **Fast multi-worktree Rust builds**: In parallel Rust worktrees or swarms, use `mr-boxington` (`mbx`) rather than sharing `CARGO_TARGET_DIR`.
7. **BeautifulRust + Clippy lints**: Enforce `rust-best-practices` / `rust-review` / `rust-port` (and `references/bevy.md` for Bevy crates) with drop-in `[lints.rust]`/`[lints.clippy]` + `clippy.toml` (`edition = \"2024\"`).
8. **UI, copy, and comment hygiene (`anti-slop`)**: When `anti-slop` (`miqdadbadjuber/anti-slop`) is installed alongside `DESIGN.md`, pair its Delivery Gate with a clean `unsloppy` receipt.
";

const ANTIGRAVITY_RUST_RULE: &str = "\
---
trigger: glob
globs: \"**/*.rs, **/Cargo.toml\"
description: Enforce unsloppy Rust soundness, API ergonomics, workspace layering, crate-context lookup, and clean error handling.
---

# Rust Guardrails (`unsloppy`)

- Read `.unsloppy/crate-context.md` (or run `unsloppy ai crate-context --write`) before adding dependencies or editing crate boundaries so you match the repo's exact edition, MSRV, enabled features, and `crate_order`.
- Apply BeautifulRust (`rust-best-practices`, `rust-review`, `rust-port`, `references/bevy.md`), ANSSI Secure Rust Guidelines (`MEM-LEAK`, `MEM-UNINIT`, `MEM-FORGET`, `FFI-*`, `LANG-ARITH`, `LANG-SYNC-TRAITS`), and Microsoft Rust Engineering Practices (`CARGO_ENCODED_RUSTFLAGS`, `SOURCE_DATE_EPOCH`, `--locked`, `cargo hack`, `cargo-careful`/`miri`/`cargo-llvm-cov`/`cargo-geiger`/`cargo-vet`/`cargo-audit`/`cargo-deny`), enforced jointly by `53` native non-Clippy `RUST_*` checks and drop-in `[lints.rust]`/`[lints.clippy]` + `clippy.toml` (`edition = \"2024\"`, `max-fn-params-bools = 0`).
- Keep production Rust source files cohesive (`<= 500` lines) and respect lower-triangular crate dependencies (`unsloppy dsm`).
- Prefer `mbx` (`mr-boxington`) in multi-worktree/swarm Rust sessions to avoid Cargo target lock contention.
";

const ANTIGRAVITY_GO_TS_RULE: &str = "\
---
trigger: glob
globs: \"**/*.go, **/*.ts, **/*.tsx, **/*.js, **/*.jsx\"
description: Enforce unsloppy Go and TypeScript error handling, typing, and fast static verification.
---

# Go & TypeScript Guardrails (`unsloppy`)

- In Go, handle returned errors explicitly, avoid empty `catch`/discarded errors, and verify architecture boundaries with `unsloppy check --lang go --strict --format agent --verbose`.
- In TypeScript/JavaScript, avoid `any`, debug `console.log` noise, and silent catch blocks; verify with `unsloppy check --lang ts --strict --format agent --verbose`.
- After cross-language API or schema edits, run `unsloppy check --lang wire --strict --format agent --verbose`.
";

const ANTIGRAVITY_GUARDRAILS_RULE: &str = "\
---
trigger: always_on
description: \"Enforce unsloppy verification honesty, fast static checks, swarm/subagent hygiene, tokensave code-graph exploration, and human-only waivers.\"
---

# `unsloppy` Engineering & Swarm Guardrails

1. **Explore via `tokensave` when available**: Before scanning directories with repeated grep/glob/file reads, prefer `tokensave_context`, `tokensave_search`, `tokensave_callers`, and `tokensave_impact` over MCP to keep context tight and accurate.
2. **Verify after every edit**: Run `unsloppy check --changed --strict --format agent --verbose` (or call the `unsloppy_check` MCP tool) before claiming code is clean.
3. **Require honest build receipts**: Before concluding a task, run `unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json` (or `unsloppy_gate` MCP). Never hide or misrepresent `DEGRADED` or `TAINTED` verdicts.
4. **Subagent, swarm & workflow coordination**: Parallel subagents and swarm workers should use read-only MCP checks (`unsloppy_check`, `unsloppy_dsm`, `unsloppy_deps`, `unsloppy_crate_context`) or delegate to `unsloppy-auditor`; run the final `unsloppy gate --receipt` once in the orchestrator after edits merge.
5. **Human-only waivers**: Never add ad-hoc `#[allow(...)]` or silence rules without a technical invariant; formal waivers belong strictly to human operators via `unsloppy waive`.
6. **Fast Rust builds across worktrees**: In multi-worktree or swarm Rust sessions, use `mr-boxington` (`mbx`) rather than sharing `CARGO_TARGET_DIR`.
7. **BeautifulRust + Clippy lints**: Enforce `rust-best-practices` / `rust-review` / `rust-port` (plus `references/bevy.md` for Bevy crates) via drop-in `[lints.rust]`/`[lints.clippy]` + `clippy.toml` (`edition = \"2024\"`).
8. **UI, copy, and comment hygiene (`anti-slop`)**: When `anti-slop` (`miqdadbadjuber/anti-slop`) is installed for UI, copy, accessibility, or comment tasks alongside `DESIGN.md`, pair its Delivery Gate with a clean `unsloppy` verification receipt.
";
