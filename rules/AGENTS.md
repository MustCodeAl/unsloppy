# `unsloppy` Engineering & Swarm Guardrails

1. **Explore via `tokensave` when available**: Before scanning large directories with repeated reads, prefer `tokensave_context`, `tokensave_search`, `tokensave_callers`, and `tokensave_impact` over MCP to keep context tight.
2. **Verify after every edit**: Run `unsloppy check --changed --strict --format agent --verbose` (or call the `unsloppy_check` MCP tool) before claiming code is clean.
3. **Require honest build receipts**: Before concluding a task, run `unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json` (or `unsloppy_gate` MCP). Never hide or misrepresent `DEGRADED` or `TAINTED` verdicts.
4. **Human-only waivers**: Never add ad-hoc `#[allow(...)]` or silence rules without a technical invariant; formal waivers belong strictly to human operators via `unsloppy waive`.
5. **Subagents, swarms & dynamic workflows**: Keep parallel subagent/swarm workers read-only for receipts (use `unsloppy_check`, `unsloppy_dsm`, `unsloppy_deps`, `unsloppy_crate_context`, or delegate to `unsloppy-auditor`). Run `unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json` once in the orchestrator after worker edits land.
6. **Fast multi-worktree Rust builds**: In parallel Rust worktrees or swarms, use `mr-boxington` (`mbx`) rather than sharing `CARGO_TARGET_DIR`.
7. **BeautifulRust + Clippy lints**: Enforce `rust-best-practices` / `rust-review` / `rust-port` (and `references/bevy.md` for Bevy crates) with drop-in `[lints.rust]`/`[lints.clippy]` + `clippy.toml` (`edition = "2024"`).
8. **UI, copy, and comment hygiene (`anti-slop`)**: When `anti-slop` (`miqdadbadjuber/anti-slop`) is installed alongside `DESIGN.md`, pair its Delivery Gate with a clean `unsloppy` receipt.
