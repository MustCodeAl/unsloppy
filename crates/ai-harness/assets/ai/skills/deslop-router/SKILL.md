---
name: deslop-router
description: Route engineering tasks to the right unsloppy workflow playbook, CLI command, MCP tool, programmatic library API, and client harness convention.
disable-model-invocation: true
---

# `unsloppy` Engineering Router

Before editing code, state the concrete goal, identify the minimal set of files impacted, and match the task to a workflow below.

## Playbook Matrix

| Task Type | Mandatory First Check | Workflow Steps |
|---|---|---|
| **Rust design / borrow error** | Run `unsloppy ai crate-context --write` & `unsloppy deps` | Read `/rust-metacognition` -> trace Domain -> Design -> Mechanics (never `.clone()` first) -> implement -> `unsloppy check --strict` |
| **Rust code review** | Run `unsloppy check --strict` & `unsloppy ai crate-context` | Read `/rust-review` -> run `fmt`/`clippy`/`test` -> audit Soundness -> Errors -> API -> Idioms -> Docs/Tests -> emit tiered report |
| **Language-to-Rust port** | Capture original behavior / tests first | Read `/rust-port` -> inventory observable behavior & obligations -> port tests first -> design idiomatic Rust API -> verify parity + `PORTING.md` + `unsloppy gate --strict` |
| **Bug fix** | Write a failing reproduction first (**Able to fail**) | Inspect producer -> transport -> consumer -> reproduce failing test -> minimal root-cause fix -> `unsloppy check --strict` -> `unsloppy gate --receipt` |
| **Feature from contract** | Define typed schema/enum in single contract crate first | Add typed contract -> update producers & exhaustive destructurers -> add Able-to-fail parity test -> run `unsloppy gate` |
| **Refactor / deslop** | Read `/deletion-first-audit` & `/comment-and-prose-hygiene` | Delete dead tests/wrappers/theater -> extract cohesive modules -> verify layering with `unsloppy dsm` and `unsloppy check --strict` (ingests `deslopfy` + `deslop-please` when installed) |
| **Wiring audit** | Run `unsloppy check --lang wire --strict` | Trace HTTP and WebSocket (WS) dispatch, emitted vs. subscribed events, and schema-to-handler parity end-to-end |
| **Formal verification** | Run `/formal-verification` | Build finite-state or invariant model -> prove it catches an injected break -> record covered files & sync commit SHA |
| **Pre-PR ship** | Compare receipts with `unsloppy inspect --diff <base-receipt.json> <head-receipt.json>` | Commit clean tree -> run `unsloppy selftest` + `unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json` -> verify `CLEAN (UNTAINTED)` -> run `/copy-clarity-review` |

## MCP Tool Quick Routing (15 Tools)

- **Health & Setup**: `unsloppy_doctor`, `unsloppy_init`, `unsloppy_hooks_install`, `unsloppy_ai_sync`, `unsloppy_rules`
- **Fast Verification & Batch Scripts**: `unsloppy_check` (`changed: true`), `unsloppy_batch_script` (`python`/`node`/`shell`/`prompt`), `unsloppy_dsm`, `unsloppy_deps`, `unsloppy_crate_context`
- **Build Gate & Receipts**: `unsloppy_gate`, `unsloppy_inspect`, `unsloppy_timings`, `unsloppy_selftest`, `unsloppy_review_copy`

## CLI Lifecycle, Config & MCP Routing

- **Layered configuration**: `unsloppy config [--json]` — inspect active config sources and resolved values across `global < mise < project < local < env` (`unsloppy.toml` with read fallback to `deslop.toml`).
- **Self-installation & updates**:
  - `unsloppy install [--method auto|mise|cargo|archive] [--hooks] [--mcp] [--all] [--dry-run]` — install binary (Cargo method uses system `rustc`), verification hooks, and MCP registrations.
  - `unsloppy upgrade [--check] [--force] [--dry-run]` (alias: `update`) — check for or apply updates.
  - `unsloppy uninstall [--mcp] [--all] [--dry-run]` — remove binary and optionally user-scope MCP registrations.
- **MCP server & client management (`mcp-dock-lib-rs`, 46 AI clients)**: `unsloppy mcp [serve|print|status|install|uninstall]` — run the `rmcp 3.14` stdio server, inspect status across detected clients + `tokensave`, or install/print client configurations.

## Programmatic Rust Library (`crates/unsloppy`)

Embed `unsloppy` directly in Rust `xtask` runners, build tools, or integration tests without spawning a subprocess:
- Entry point: `Unsloppy::new(root)` returning typed `Result<_, UnsloppyError>`.
- Request builders: `CheckRequest::changed().strict()` (or `::full_repo()`) -> `client.check(...)`; `BatchScriptOptions::new(BatchScriptFormat::Python)` -> `client.batch_script(...)`; `GateRequest::pre_commit()` / `::post_build()` / `::pre_pr()` -> `client.gate(...)`.
- Additional methods: `.config()`, `.doctor()`, `.init(mode)`, `.dsm()`, `.deps()`, `.timings(...)`, `.crate_context()`, `.selftest(...)`, `.hooks(provider, mode)`, `.sync_harnesses(mode)`, plus `Unsloppy::packs()` and `Unsloppy::rules()`.

## Harness Adapter Reference

| Concept | Antigravity | Claude Code | Codex | Cursor |
|---|---|---|---|---|
| Plugin manifest | `.antigravity-plugin/plugin.json` (and root `plugin.json`) | `.claude-plugin/plugin.json` | `.codex-plugin/plugin.json` | `.cursor-plugin/plugin.json` |
| MCP config | `mcp_config.json` / `.agents/mcp_config.json` | `.mcp.json` | `.mcp.json` | `.mcp.json` |
| Lifecycle hooks | `hooks.json` / `.agents/hooks.json` (`PostToolUse` + `Stop`) | `.claude/settings.json` | `.codex/hooks.json` | `.cursor/hooks.json` |
| Rules | `rules/AGENTS.md` + glob `rules/*.md` + `.agents/rules/` | `CLAUDE.md` | `AGENTS.md` | `.cursor/rules/` |
| Explicit-only skill | `disable-model-invocation: true` | `disable-model-invocation: true` | `agents/openai.yaml` (`allow_implicit_invocation: false`) | `disable-model-invocation: true` |
| Subagents | `invoke_subagent` / `agy --agent deslop-verifier` (omit Cursor `model:` slugs) | `Agent` tool (`model` + `effort`) | `spawn_agent` with verbatim agent instructions | `Task` tool |
