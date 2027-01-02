---
name: unsloppy-setup
description: Install, configure, and verify unsloppy static analysis, workspace layering, and honest build gates on Rust, Go, or TypeScript repositories.
---

# Setup `unsloppy`

1. **Install or update `unsloppy`**:
   ```bash
   curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh
   unsloppy install --all
   unsloppy upgrade --check
   ```

2. **Check toolchains and optional external companions**:
   ```bash
   unsloppy doctor
   ```
   Resolve any `[BLOCKING]` toolchain issues. Optional third-party external CLIs that `unsloppy` invokes automatically over subprocess when installed on `PATH`:
   - `mr-boxington` (`mbx`) for shared Cargo build caching across worktrees.
   - `tokensave` for local semantic code-graph MCP queries.
   - `deslop-please` (`>= 0.3.0`, `0.4.0+` recommended) for multi-language structural checks (`module-cycle`, `tangle`, `field-leak`, `shallow-module`, `wide-directory`, `long-file`, `time-in-test`, plus `repeated-work` and `repeated-logic` in `0.4.0+`).
   - `deslopfy` (`>= 0.5.0`) for additional Rust static checks.
   - `anti-slop` for UI/copy review alongside `DESIGN.md`.

3. **Initialize workspace configuration and crate context**:
   ```bash
   unsloppy init
   unsloppy init --apply
   unsloppy config
   unsloppy ai crate-context --write
   ```

4. **Run static checks, architecture DSM, and build gate**:
   ```bash
   unsloppy check --strict
   unsloppy dsm
   unsloppy selftest
   unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json
   unsloppy inspect .unsloppy/receipt.json
   ```
   Confirm `Receipt Verdict` reads `CLEAN (UNTAINTED ...)`.

5. **Sync agent harnesses and MCP registrations**:
   ```bash
   unsloppy ai sync
   unsloppy ai hooks --provider all --dry-run
   unsloppy mcp status
   unsloppy mcp install --provider all --dry-run
   ```
