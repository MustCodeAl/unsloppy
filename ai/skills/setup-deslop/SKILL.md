---
name: setup-deslop
description: Set up and run the unsloppy code-quality, architectural layering, and verification-honesty harness on a Rust, Go, or TypeScript repository.
---

# Setup `unsloppy`

Run these steps in order when installing, onboarding, or verifying a repository:

0. **Install or update `unsloppy` (if not already on `PATH`)**:
   - Quick installer (auto-detects `mise`, prebuilt GitHub release tarball with `SHA256SUMS` verification, or `cargo install --git ...` using system `rustc`):
     ```bash
     curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh
     # Or via an existing unsloppy binary to also wire hooks + MCP across clients:
     unsloppy install --all
     unsloppy upgrade --check    # later: check for or apply updates (uninstall via `unsloppy uninstall`)
     ```

1. **Check local tools, system `rustc`, `deslopfy`, `deslop-please`, `mbx`, `tokensave`, `anti-slop`, and environment conflicts**:
   ```bash
   unsloppy doctor
   ```
   `unsloppy doctor` probes your **system default `rustc`** directly (never downloading a pinned `rustup` toolchain; notes when a repo defines `rust-toolchain.toml` or `rust-toolchain`). Fix any `[BLOCKING]` items (missing compilers, missing `RUSTC_WRAPPER` binary, or conflicting `RUSTC_WRAPPER` settings).
   - For multi-language structural architecture linting (module cycles, tangles, field leaks, shallow modules, wide directories, long files, `time-in-test`), install `deslop-please` v0.3.0+: `cargo install deslop-please --locked`.
   - For deterministic AI-slop Rust linting alongside `deslop-please`, install `deslopfy` v0.5.0+: `cargo install deslopfy --locked`.
   - For fast shared Rust builds across worktrees, install and set up `mr-boxington` (`mbx`):
     ```bash
     cargo install mbx --locked && mbx setup && mbx doctor
     ```
   - For local semantic code-graph MCP intelligence across 50+ languages, install and initialize `tokensave`:
     ```bash
     cargo install tokensave && tokensave install && tokensave init
     ```
   - For AI UI, copy, accessibility, and code-comment slop filtering alongside `DESIGN.md`, install `anti-slop` (`miqdadbadjuber/anti-slop`):
     ```bash
     npx antislop-ai
     # or for Antigravity:
     agy plugin install https://github.com/miqdadbadjuber/anti-slop
     ```

2. **Preview and initialize starter guardrails, layered config, and rich crate context**:
   ```bash
   unsloppy init                         # dry-run preview (no files modified)
   unsloppy init --apply                 # write starter configs (unsloppy.toml, clippy.toml, deny.toml) and hooks atomically
   unsloppy config                       # inspect resolved layered config (global < mise < project < local < env)
   unsloppy ai crate-context --write     # write .unsloppy/crate-context.md (edition, MSRV, lints, crate graph, features, guides)
   ```

3. **Run fast static checks and architecture layering checks (zero AI, < 500ms)**:
   ```bash
   unsloppy check --strict
   unsloppy dsm
   ```
   Fix every reported `What` / `Why` / `Fix` item. Only a human operator may record an unavoidable waiver in the CLI (`unsloppy waive <RULE_ID> --reason "<concrete invariant >= 12 chars>"` in `.unsloppy/waivers.json`; MCP refuses agent-issued waivers).

4. **Run the full build gate, selftest, timing check, and verify an honest receipt**:
   ```bash
   unsloppy selftest
   unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json
   unsloppy timings                      # parses target/cargo-timings/cargo-timing*.html (or pass --file <path>)
   unsloppy inspect .unsloppy/receipt.json
   ```
   Verify `Receipt Verdict` reads `CLEAN (UNTAINTED ...)`.

5. **Sync agent harnesses, install lifecycle hooks, and register MCP servers via `mcp-dock-lib-rs` (46 supported AI clients)**:
   ```bash
   unsloppy ai sync
   unsloppy ai hooks --provider all --dry-run
   unsloppy ai hooks --provider all
   unsloppy mcp status
   unsloppy mcp print --client all --with-tokensave
   unsloppy mcp install --provider all --dry-run
   # Validate Antigravity plugin locally when `agy` CLI is installed:
   agy plugin validate .
   ```
