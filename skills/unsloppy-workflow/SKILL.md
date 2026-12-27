---
name: unsloppy-workflow
description: Route engineering tasks to the right unsloppy CLI command, MCP tool, programmatic Rust library API, and harness workflow.
disable-model-invocation: true
---

# `unsloppy` Engineering Workflow

State the concrete target and minimal impacted files before editing, then follow the matching lane below.

## Task Routing

| Task Type | First Check | Workflow |
|---|---|---|
| **Rust design or borrow error** | `unsloppy ai crate-context --write` and `unsloppy deps` | Read `/rust-metacognition`, solve ownership at the design layer instead of cloning, then run `unsloppy check --changed --strict --format agent --verbose` |
| **Rust code review** | `unsloppy check --strict --format agent --verbose` and `unsloppy ai crate-context` | Read `/rust-review`, verify `fmt`/`clippy`/`nextest`, audit soundness, errors, BeautifulRust idioms, public API, docs/tests |
| **Porting code to Rust** | Capture behavioral specs and tests first | Read `/rust-port`, port tests first, map idioms to ownership/`Result`/`Option`/enums, verify parity + `unsloppy gate --strict` |
| **Bug fix** | Write a failing reproduction first | Trace producer -> transport -> consumer, apply minimal root-cause fix, verify with `unsloppy check --changed --strict --format agent --verbose` and `unsloppy gate --receipt` |
| **Refactor & cleanup** | Read `/deletion-first-audit` & `/comment-and-prose-hygiene` | Delete dead code/wrappers, use `unsloppy plan --script python` (`--shard N/M`) for multi-file waves, verify layering with `unsloppy dsm` and `unsloppy check --strict --format agent --verbose` |
| **Cross-layer contract audit** | `unsloppy check --lang wire --strict` | Verify HTTP/WS route dispatch, emitted vs. consumed events, and schema parity |
| **Formal verification** | Read `/formal-verification` | Model invariants, confirm injected defect detection, record covered files and commit SHA |
| **Pre-PR verification** | `unsloppy inspect --diff <base> <head>` | Commit clean tree, run `unsloppy selftest` + `unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json`, confirm `CLEAN (UNTAINTED)` |

## MCP Tools (15 Tools, 6 Prompts)

- **Setup & Inspection**: `unsloppy_doctor`, `unsloppy_init`, `unsloppy_hooks_install`, `unsloppy_ai_sync`, `unsloppy_rules`
- **Fast Verification & Batch Scripts**: `unsloppy_check`, `unsloppy_batch_script`, `unsloppy_dsm`, `unsloppy_deps`, `unsloppy_crate_context`
- **Gate & Receipts**: `unsloppy_gate`, `unsloppy_inspect`, `unsloppy_timings`, `unsloppy_selftest`, `unsloppy_review_copy`

## CLI & Programmatic Library (`crates/unsloppy`)

- **Config**: `unsloppy config [--json]` inspects 6-layer precedence (`defaults < global < mise < project < local < env`).
- **Lifecycle**: `unsloppy install`, `unsloppy upgrade [--check]`, `unsloppy uninstall`.
- **MCP client setup (`mcp-dock-lib-rs`)**: `unsloppy mcp [serve|print|status|install|uninstall]`.
- **Rust library embedding**: `Unsloppy::new(root)` with `CheckRequest`, `BatchScriptOptions`, `GateRequest`, `.dsm()`, `.deps()`, `.doctor()`, `.crate_context()`, `.selftest()`.

## Harness Paths

| Concept | Antigravity | Claude Code | Codex | Cursor |
|---|---|---|---|---|
| Plugin manifest | `.antigravity-plugin/plugin.json` (`plugin.json`) | `.claude-plugin/plugin.json` | `.codex-plugin/plugin.json` | `.cursor-plugin/plugin.json` |
| MCP config | `mcp_config.json` | `.mcp.json` | `.mcp.json` | `.mcp.json` |
| Hooks | `hooks.json` | `.claude/settings.json` | `.codex/hooks.json` | `.cursor/hooks.json` |
| Rules | `rules/AGENTS.md` + `rules/*.md` + `.agents/rules/unsloppy-guardrails.md` | `CLAUDE.md` | `AGENTS.md` | `.cursor/rules/` |
| Auditor subagent | `agents/unsloppy-auditor.md` | `agents/unsloppy-auditor.md` | `agents/unsloppy-auditor.md` | `agents/unsloppy-auditor.md` |
