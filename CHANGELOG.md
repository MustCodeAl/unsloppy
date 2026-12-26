# Changelog

All notable changes to `unsloppy` are documented in this file.

## [0.7.0] - 2026-12-26

### Added
- **Batch Script Generation Helpers (`unsloppy-core-receipt::batch_script`)**:
  - New programmatic API (`BatchScriptFormat`, `BatchScriptScope`, `BatchScriptFalsePositives`, `BatchScriptOptions`, `GeneratedBatchScript`, `generate_batch_script`) re-exported from `unsloppy` alongside `CheckOutcome::generate_batch_script` and `Unsloppy::batch_script`.
  - New CLI flags on `unsloppy plan`: `--script <python|node|shell|prompt>`, `--script-scope <all|mechanical-only|blockers-only>`, `--rule <ID>`, `--include-fp`, and `-o/--out <file>`.
  - New `unsloppy_batch_script` MCP tool (bringing the stdio MCP server to 15 tools + 6 guided prompts).
  - Generated Python and Node/Bun scripts separate Wave A (`P0`/`P1` blockers) from Wave B cleanup, isolate manifest/structural files, edit bottom-up (`lines_desc`), preview unified diffs in dry-run mode, preserve file permissions via atomic same-directory temp renames on `--apply`, and run safe mechanical transforms (`RUST_DBG_OR_TODO`, `TS_CONSOLE_IN_PROD`, `GO_FMT_PRINT_PROD`, `RUST_ALLOW_WITHOUT_REASON`) while printing `+-2`-line context for contextual/structural findings.
  - Generated POSIX `/bin/sh` scripts apply safe POSIX single-quote escaping and wave-ordered `nl`/`sed` inspection.
  - Upgraded the Antigravity HTML dashboard (`ai/ui/deslop-dashboard.html`) batch-script generator to match the new wave-ordered, atomic, diff-previewing templates and added `unsloppy_batch_script` to `MCP_CATALOG`.
- **crates.io Release Packaging Readiness**:
  - Renamed all workspace helper packages under the `unsloppy-*` namespace (`unsloppy-core-contract` through `unsloppy-cli`, keeping `unsloppy` as the primary library facade and `[lib]` crate names unchanged).
  - Replaced the Git dependency on `mcp-dock-lib-rs` with crates.io `mcp-dock-lib-rs = "0.4.3"` and upgraded `usage-rs` / `usage-lib` to `"7.7"`.
  - Added full crates.io package metadata (`description`, `repository`, `homepage`, `documentation`, `readme`, `keywords`, `categories`, `[package.metadata.docs.rs]`) across all 14 workspace crates.
  - Bundled standalone canonical AI assets under `crates/ai-harness/assets/ai/` with an automated workspace parity test so `unsloppy-ai-harness` packages cleanly outside the monorepo root.
  - Added `scripts/publish-crates.sh` (dry-run `--check` by default) and `mise run package:check` / `mise run doc` tasks.

### Fixed
- `unsloppy dsm` (`load_workspace_graph`) now resolves `[workspace.dependencies]` `package = "..."` aliases and `CORE_BOUNDARY_DAG` (`check_layer_ordering`) now recognizes layer segments on workspace-prefixed crate names such as `unsloppy-core-*` and `unsloppy-pack-*`.
- `concurrency.rs` now treats `unsloppy.toml` as a serial manifest lock alongside `deslop.toml` and `Cargo.toml`.
- `unsloppy plan --md` heading now reads `## unsloppy remediation plan`.

## [0.6.0] - 2026-12-23

- Initial unified `unsloppy` release with 98 deterministic D0 rules, 14-crate lower-triangular DSM, programmatic library crate, `rmcp 3.14` stdio MCP server, `usage-rs` declarative CLI, and full `deslop-please` / `cargo-deslopfy` / `tokensave` / `anti-slop` companion integration.
