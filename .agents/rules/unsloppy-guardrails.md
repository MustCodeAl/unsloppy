---
trigger: always_on
description: "Enforce unsloppy verification honesty, fast static checks, swarm/subagent hygiene, tokensave code-graph exploration, and human-only waivers."
---

# `unsloppy` Engineering & Swarm Guardrails

1. **Explore via `tokensave` when available**: Before scanning directories with repeated grep/glob/file reads, prefer `tokensave_context`, `tokensave_search`, `tokensave_callers`, and `tokensave_impact` over MCP to keep context tight and accurate.
2. **Verify after every edit**: Run `unsloppy check --changed --strict --format agent --verbose` (or call the `unsloppy_check` MCP tool) before claiming code is clean.
3. **Require honest build receipts**: Before concluding a task, run `unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json` (or `unsloppy_gate` MCP). Never hide or misrepresent `DEGRADED` or `TAINTED` verdicts.
4. **Subagent, swarm & workflow coordination**: Parallel subagents and swarm workers should use read-only MCP checks (`unsloppy_check`, `unsloppy_dsm`, `unsloppy_deps`, `unsloppy_crate_context`) or delegate to `unsloppy-auditor`; run the final `unsloppy gate --receipt` once in the orchestrator after edits merge.
5. **Human-only waivers**: Never add ad-hoc `#[allow(...)]` or silence rules without a technical invariant; formal waivers belong strictly to human operators via `unsloppy waive`.
6. **Fast Rust builds across worktrees**: In multi-worktree or swarm Rust sessions, use `mr-boxington` (`mbx`) rather than sharing `CARGO_TARGET_DIR`.
7. **BeautifulRust + Clippy lints**: Enforce `rust-best-practices` / `rust-review` / `rust-port` (plus `references/bevy.md` for Bevy crates) via drop-in `[lints.rust]`/`[lints.clippy]` + `clippy.toml` (`edition = "2024"`).
8. **UI, copy, and comment hygiene (`anti-slop`)**: When `anti-slop` (`miqdadbadjuber/anti-slop`) is installed for UI, copy, accessibility, or comment tasks alongside `DESIGN.md`, pair its Delivery Gate with a clean `unsloppy` verification receipt.
