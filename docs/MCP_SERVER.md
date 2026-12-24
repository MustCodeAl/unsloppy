# MCP Server & Multi-Agent Setup Guide

`unsloppy` ships a stdio **Model Context Protocol (MCP)** server (`unsloppy mcp`) built on **`rmcp` `3.14`** (`#[tool_router]`, `#[prompt_router]`, and `schemars`-generated `inputSchema`/`outputSchema`), exposing `annotations`, `structuredContent`, 14 verification/architecture tools, and 6 guided prompts.

## 1. Quick Registration Across Agents

`unsloppy mcp install` supports **Claude Code**, **Codex**, **Cursor**, and **Google Antigravity** (alias `agy`):

```bash
# Preview changes across all supported agents
unsloppy mcp install --provider all --dry-run

# Register with Google Antigravity (global: ~/.gemini/config/mcp_config.json)
unsloppy mcp install --provider antigravity --scope user

# Register with Google Antigravity (workspace: .agents/mcp_config.json)
unsloppy mcp install --provider antigravity --scope project

# Register with Cursor (.cursor/mcp.json or ~/.cursor/mcp.json)
unsloppy mcp install --provider cursor --scope project

# Register with Claude Code or Codex
unsloppy mcp install --provider claude --scope project
unsloppy mcp install --provider codex

# Check registration status for all agents + tokensave
unsloppy mcp status
```

To print ready-to-paste snippets (optionally bundled with `tokensave`):

```bash
unsloppy mcp print --client all
unsloppy mcp print --client antigravity --with-tokensave
```

## 2. Exposed MCP Tools (14 Verification, Architecture & Setup Tools)

Mutating setup tools (`unsloppy_init`, `unsloppy_hooks_install`) default to dry-run previews (`apply: false`). Waivers (`unsloppy waive`) remain strictly human-only in the CLI so an agent cannot silently waive its own findings; calling `unsloppy_waive` returns a refusal explaining how the operator can run `unsloppy waive` in the CLI.

| Tool Name | Purpose |
|---|---|
| `unsloppy_doctor` | Probes local toolchains, `mbx`, `mise`, `deslop-please` (>= 0.3.0), `deslopfy` (>= 0.5.0), `tokensave`, `anti-slop`, and `RUSTC_WRAPPER` conflicts. |
| `unsloppy_check` | Runs sub-second `D0` static checks plus companion findings (`changed`, `strict`, `lang`, triage filters). |
| `unsloppy_gate` | Runs `D0` + `D1`/`D2` verification gate and returns structured step outcomes + honest receipt. |
| `unsloppy_inspect` | Inspects a receipt or diffs `base` vs. `head` receipts for regressions. |
| `unsloppy_deps` | Audits `Cargo.lock` for duplicate versions, git sources, native TLS, and features. |
| `unsloppy_ai_sync` | Verifies or syncs canonical `ai/` files to plugin and `.agents/` manifests. |
| `unsloppy_review_copy` | Builds the blind third-party copy-clarity review packet using live `usage-rs` help output. |
| `unsloppy_selftest` | Runs planted-defect self-verification proving rules catch real bugs. |
| `unsloppy_crate_context` | Emits offline project crate context or inspects a cached `$CARGO_HOME` crate's `pub` API. |
| `unsloppy_dsm` | Renders the workspace Dependency Structure Matrix (DSM), crate coupling metrics, and upper-triangular DAG violations. |
| `unsloppy_timings` | Parses `cargo build --timings` HTML reports to rank slowest crates and duplicate versions. |
| `unsloppy_rules` | Searches/lists the deterministic rule catalog by language or keyword with exact rule IDs and fixes. |
| `unsloppy_init` | Previews (dry-run by default) or applies starter guardrails, `mise.mbx.toml`, and project config. |
| `unsloppy_hooks_install` | Previews (dry-run by default) or installs verification hooks for Claude Code, Codex, Cursor, Antigravity, Git, or all clients. |

## 3. Guided MCP Prompts (6 Prompts)

Clients supporting `prompts/list` and `prompts/get` can invoke:

- `rust_best_practices`
- `rust_metacognition`
- `rust_review`
- `rust_port`
- `deletion_first_audit`
- `copy_clarity_review`
