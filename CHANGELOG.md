# Changelog

All notable changes to `unsloppy` are documented in this file.

## [0.8.0] - 2026-12-26

### Added

- **Native Twelve-Factor App (`CORE_12F_*`), hardcoded local path, comment, and library-backed UI/WCAG/copy checks (`crates/core-scanner/src/{twelve_factor,ui_rules,rules}/`)**: Added 23 native first-party D0 rules (`CORE_HARDCODED_LOCAL_PATH`, `CORE_COMMENT_SLOP`, 5 Twelve-Factor rules `CORE_12F_HARDCODED_BACKING_URL` / `CORE_12F_COMMITTED_DOTENV` / `CORE_12F_HARDCODED_SERVER_BIND` / `CORE_12F_DAEMONIZE_OR_PIDFILE` / `CORE_12F_LOGFILE_ROUTING`, plus 16 `UI_*` rules backed by `cssparser`, `csscolorparser`, and `scraper` including `UI_MISSING_IMG_ALT`, `UI_UNLABELED_FORM_CONTROL`, `UI_SKIPPED_HEADING_LEVEL`, `UI_POSITIVE_TABINDEX`, and `UI_TRANSITION_ALL`, bringing native D0 rules to 121) with full planted-defect selftests (`124/124`).
- **IDE & terminal completions via `usage-ide-completions = "0.1"` (`unsloppy completions warp|inshellisense|inshellisense-json|carapace|nushell|warp-workflows`)**: Powered by the standalone published `usage-ide-completions` crate with committed Warp Fig spec (`completions/warp/unsloppy.ts`) and Warp Workflows YAML (`completions/warp/unsloppy-workflows.yaml`).
- **Docs7 documentation site (`docs/docs.json`, `docs/index.mdx`, and componentized `docs/*.mdx`)**: Added Docs7 configuration (`filterSidebar`, `agentSetup`, 4-tab navigation, redirects) and upgraded all 14 guides to Docs7 MDX components (`<Badge>`, `<Card>`, `<Columns>`, `<CodeGroup>`, `<Note>`, `<Tip>`, `<Warning>`, styled Mermaid diagrams), plus `rmcp 3.17` dependency alignment and `mise.toml` + `mr-boxington` CI caching.
- **Rich ANSI human terminal output (`crates/core-io/src/style.rs`, `crates/core-receipt/src/{render_human,render_batch,render_opts,render}.rs`)**: Added high-contrast semantic badge pills (`ERROR`/`WARN`/`PASS`/`FAIL`/`SKIP`/`BATCH PLAN`), colorized left-rail rule cards (`╭─`/`│`/`╰─`), inline `` `code` `` highlighting, priority breakdown chips, dual-tone score meters, colorized legend items, and automatic shared-`what` deduplication with compact aligned per-file line grouping (`file : lines 12, 45, 89`).
- **Resilient uncompilable-code verification gate (`crates/core-runner/src/step_exec.rs`, `crates/pack-rust/src/build_gate/mod.rs`)**: Added structured rustc compiler-error detection and extraction (`is_rust_compile_failure`, `count_rust_compile_errors`), keeping non-compiling checks (`static_audit`, `rust_fmt`, `rust_deny`, `rust_machete`, `rust_deslop_please`, `rust_deslopfy`) running in parallel while short-circuiting downstream compile-dependent steps (`rust_test`, `rust_doc`, `rust_kani`, `rust_semver_checks`) cleanly when compilation fails instead of re-compiling repeatedly.
- **Fast pure-Rust `PATH` probing & full parallel check/gate execution (`crates/core-io/src/exec.rs`, `crates/core-runner/src/{runner,companion_tokensave,companion_findings,companion_deslop_please}.rs`, `crates/pack-rust/src/{lib,scan/test_mods,build_gate/mod}.rs`)**: Added `binary_exists_on_path` and process-wide `PATH`-keyed `probe_tool` caching, parallelized `scan_core_filtered` + all language packs + external companions + `tokensave` sub-commands + `collect_cfg_test_module_paths` + `collect_provenance`, and split `run_rust_build_steps` into concurrent non-compile and Cargo-compile tracks.

### Changed

- **Independent `unsloppy` identity (`ai/`, `crates/ai-harness/`, `crates/pack-rust/`, `DESIGN.md`, `mise.toml`, `README.md`, `docs/`)**: Renamed all remaining legacy harness/module/task names (`deslop-router` -> `unsloppy-workflow`, `setup-deslop` -> `unsloppy-setup`, `deslop-verifier` -> `unsloppy-auditor`, `deslop-dashboard.html` -> `unsloppy-workbench.html`, `.agents/rules/deslop-guardrails.md` -> `.agents/rules/unsloppy-guardrails.md`, `beautiful_rust.rs` -> `rust_idioms.rs` / `idiom_rules.rs`, `mise.toml` `deslop:*` -> `unsloppy:*`, new geometric `unsloppy` emblem SVG) and clearly documented optional user-installed external CLI companions separately from `unsloppy`'s native engine.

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
