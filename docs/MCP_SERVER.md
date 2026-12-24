# MCP Server & Multi-Agent Setup Guide

`unsloppy` ships a stdio **Model Context Protocol (MCP)** server (`unsloppy mcp`) built on **`rmcp` `3.14`** (`#[tool_router]`, `#[prompt_router]`, and `schemars`-generated `inputSchema`/`outputSchema`), exposing `annotations`, `structuredContent`, 14 verification/architecture tools, and 6 guided prompts.

Client detection, registration, drift inspection, and snippet rendering are powered by **[`mcp-dock-lib-rs`](https://github.com/MustCodeAl/mcp-dock-lib-rs) `v0.4.0`**, which supports **46 verified AI clients** out of the box.

## 1. Supported AI Clients (`mcp-dock-lib-rs` `v0.4.0`, 46 Clients)

Running `unsloppy mcp install --provider all` or `unsloppy mcp status` auto-detects installed clients across all 46 native targets in `mcp-dock-lib-rs` `v0.4.0`:

- **IDEs**: Google Antigravity, Cursor, VS Code, VS Code Insiders, Visual Studio, JetBrains (Junie / AI Assistant), Windsurf, Android Studio, Trae, and Trae CN.
- **Editors & Neovim**: Zed and MCPHub (`mcphub.nvim`).
- **IDE extensions**: Augment Code, Cline, Kilo, and Roo Code.
- **CLIs**: Claude Code, OpenAI Codex, Gemini CLI, Copilot CLI, Amazon Q Developer, Amp, Droid, Block Goose, Grok, Hermes, Kimi, Kiro, OMP, OpenClaw, OpenCode, Pi, Plank, Qwen Code, Mistral Vibe, Charmbracelet Crush, and Atlassian Rovo Dev.
- **Terminals**: Warp and oterm.
- **Desktop apps & launchers**: Claude Desktop, Raycast, AnythingLLM Desktop, Chatbox, 5ire, Jan, and LM Studio.

Config writes are atomic with backup protection, preserve TOML/YAML comments, and refuse to silently strip JSONC comments.

## 2. Quick Registration Across Agents

Target every detected client at once (`--provider all`) or target a single named client (`claude`, `codex`, `cursor`, or `antigravity` / `agy`):

```bash
# Preview changes across every detected client (out of 46 supported clients)
unsloppy mcp install --provider all --dry-run

# Apply user-scope registration across all detected clients
unsloppy mcp install --provider all --scope user

# Register with Google Antigravity (global: ~/.gemini/config/mcp_config.json)
unsloppy mcp install --provider antigravity --scope user

# Register with Google Antigravity (workspace: .agents/mcp_config.json)
unsloppy mcp install --provider antigravity --scope project

# Register with Cursor (.cursor/mcp.json or ~/.cursor/mcp.json)
unsloppy mcp install --provider cursor --scope project

# Register with Claude Code or Codex
unsloppy mcp install --provider claude --scope project
unsloppy mcp install --provider codex

# Inspect registration status (registered / drifted / not-registered) + tokensave
unsloppy mcp status
unsloppy mcp status --json

# Remove registrations cleanly
unsloppy mcp uninstall --provider all --scope user --dry-run
```

To print ready-to-paste snippets (optionally bundled with `tokensave`):

```bash
# Prints snippets for Antigravity, Claude Code, Codex, Cursor, JetBrains,
# MCPHub Neovim, Raycast, VS Code, Windsurf, and Zed
unsloppy mcp print --client all

# Single client paired with tokensave (`tokensave serve`)
unsloppy mcp print --client antigravity --with-tokensave
```

## 3. Exposed MCP Tools (14 Verification, Architecture & Setup Tools)

Mutating setup tools (`unsloppy_init`, `unsloppy_hooks_install`) default to dry-run previews (`apply: false`). Waivers (`unsloppy waive`) remain strictly human-only in the CLI so an agent cannot silently waive its own findings; calling `unsloppy_waive` returns a refusal explaining how the operator can run `unsloppy waive` in the CLI.

| Tool Name | Purpose |
|---|---|
| `unsloppy_doctor` | Probes system toolchains (`probe_system_tool`), `mbx`, `mise`, `deslop-please` (>= 0.3.0), `deslopfy` (>= 0.5.0), `tokensave`, `anti-slop`, and `RUSTC_WRAPPER` conflicts. |
| `unsloppy_check` | Runs sub-second `D0` static checks plus companion findings (`changed`, `strict`, `lang`, triage filters, grouping, verbosity, field/section shaping). |
| `unsloppy_gate` | Runs `D0` + `D1`/`D2` verification gate and returns structured step outcomes + honest receipt. |
| `unsloppy_inspect` | Inspects a receipt or diffs `base` vs. `head` receipts for regressions. |
| `unsloppy_deps` | Audits `Cargo.lock` for duplicate versions, git sources, native TLS, and declared workspace features. |
| `unsloppy_ai_sync` | Verifies or syncs canonical `ai/` files to plugin and `.agents/` manifests. |
| `unsloppy_review_copy` | Builds the blind third-party copy-clarity review packet using live `usage-rs` help output. |
| `unsloppy_selftest` | Runs planted-defect self-verification (`101/101`) proving rules and receipt diffs catch real bugs. |
| `unsloppy_crate_context` | Emits offline project crate context or inspects a cached `$CARGO_HOME` crate's `pub` API. |
| `unsloppy_dsm` | Renders the workspace Dependency Structure Matrix (DSM), crate coupling metrics, and upper-triangular DAG violations. |
| `unsloppy_timings` | Parses `cargo build --timings` HTML reports to rank slowest crates and duplicate versions. |
| `unsloppy_rules` | Searches/lists the deterministic rule catalog by language or keyword with exact rule IDs, rationales, and fixes. |
| `unsloppy_init` | Previews (dry-run by default) or applies starter `clippy.toml`, `deny.toml`, `unsloppy.toml`, `.unsloppy/rust-lints.toml`, and hooks. |
| `unsloppy_hooks_install` | Previews (dry-run by default) or installs verification hooks for Claude Code, Codex, Cursor, Antigravity, Git, or all clients. |

## 4. Guided MCP Prompts (6 Prompts)

Clients supporting `prompts/list` and `prompts/get` can invoke:

- `rust_best_practices`
- `rust_metacognition`
- `rust_review`
- `rust_port`
- `deletion_first_audit`
- `copy_clarity_review`
