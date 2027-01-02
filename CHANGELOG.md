# Changelog

All notable changes to `unsloppy` are documented in this file.

## [0.11.0] - 2027-01-02

### Added

- **BarrierLab WCAG 2.2 and HTML5 conformance scanning (`UI_A11Y_STATIC`, `UI_HTML_CONFORM`, `crates/scan/src/ui_rules/barrierlab.rs`)**: Added in-process `a11y-static` (with path-traversal-safe local stylesheet cascade resolution) and `html-conform` checks for `.html` and `.htm` files, expanding native D0 rules from 122 to 124 (18 `UI_*` rules) while suppressing overlapping legacy HTML rules.
- **Optional `auditmysite` SARIF 2.1.0 gate ingestion (`crates/engine/src/companions/auditmysite.rs`, `crates/schema/src/types/mod.rs`)**: Added `[auditmysite]` settings to `RepoConfig` to ingest `.unsloppy/auditmysite.sarif` (or configured `report`) in `check` and `gate` and optionally run `auditmysite` against configured URLs during `gate`.
- **`ToolProbe::Broken` diagnostics in `doctor` (`crates/sys/src/exec.rs`, `crates/engine/src/doctor_companions.rs`, `crates/engine/src/pack.rs`)**: Separated missing tools from installed binaries that fail at launch (such as missing dynamic libraries) and surfaced `--force` reinstall hints.
- **`hk`/`pkl` hook backend, parallel companion scheduler, and live MCP controls (`crates/harnesses/src/hooks_hk.rs`, `crates/engine/src/scheduler/`, `crates/mcp/src/live/`)**: Added `hk` git-hook generation (`unsloppy hooks install --backend hk`), adaptive `StepScheduler` concurrency (`--jobs`), `repo_has_semver_target` gating, and live MCP control tools.

### Changed

- **CLI `usage-rs 8.0`, `oxlint --deny-warnings`, and modular splits (`Cargo.toml`, `crates/cli/`, `crates/lang-ts/src/build_gate.rs`, `crates/engine/`)**: Upgraded to `usage-rs 8.0`, `usage-ide-completions 0.3`, and `usage-mcp-bridge 0.2.1`; passed `--deny-warnings` to `oxlint` in D1 TypeScript linting so lint warnings fail the gate; broke module cycles across `unsloppy-engine`; and aligned `selftest` probes with BarrierLab rule delegation.

## [0.10.2] - 2026-12-31

### Changed

- **Engine runner and cache modularization (`crates/engine/src/runner/{mod,check,gate,helpers}.rs`, `crates/engine/src/native_cache/{mod,core,tags}.rs`, `crates/engine/src/companion_cache.rs`, `crates/engine/src/companion_findings.rs`)**: Grouped `runner`, `check`, `gate`, and `helpers` under `crates/engine/src/runner/` to keep `crates/engine/src/` within directory width limits while preserving `unsloppy_engine::runner::*`; extracted shared Turso cache policy, stamping, and pruning helpers into `native_cache/core.rs`; decomposed `CompanionFingerprints::compute` into cohesive helpers; and replaced five duplicated companion-cache closures with a shared `run_cached_companion` helper.
- **Complexity and AST deduplication refactors (`crates/lang-rust/src/{ast/common,ast/macro_descent,ast/regions,doctor_init,scan/source}.rs`, `crates/report/src/render/{human,verbose}.rs`, `crates/scan/src/ui_rules/html.rs`)**: Moved `has_test_attr`/`item_attrs` ownership to `ast::common` with shared `item_attrs_mut`, replaced repeated doctor probe spawns with a declarative table, split `scan_single_rust_file`, `render_check_human`, `render_rule_entry`, `render_verbose_group`, and `scan_html_document` into cohesive helpers, and replaced direct prefix slicing in `find_block_line_offset` with checked slicing.
- **Dependencies and copy hygiene (`Cargo.toml`, `crates/cli/Cargo.toml`, `crates/cli/src/args/usage_tests.rs`, `crates/cli/src/{cmd_catalog,cmd_lifecycle,cmd_manage,commands}.rs`, `crates/engine/src/{companion_antislop,companions/tokensave,selftest}.rs`)**: Upgraded `usage-rs` from `7.7` to `7.8` (aligned with `usage-ide-completions 0.1.0` and `usage-mcp-bridge 0.1.0`), upgraded `usage-lib` dev-dependency from `7.7` to `8.0`, refreshed patch dependencies (`rmcp`, `tokio`, `syn`, `proc-macro2`, `serde_json`, `thiserror`), replaced em dashes in authored CLI messages, docs, and companion strings with colons or commas, and updated the stale `deslop` doc reference in `companions/tokensave.rs`.

## [0.10.1] - 2026-12-29

### Changed

- **Eliminated duplicate companion execution in `gate` & pushed `--tool` selection upstream (`crates/engine/src/{gate_runner,runner,companion_cache}.rs`, `crates/engine/src/companions/{select,findings}.rs`)**: `run_gate` now reuses its single D0+companion check pass instead of executing companions twice, and `--tool <name>` filters companions before process spawn rather than post-filtering findings.
- **Scoped `--changed` companion fingerprinting & O(1) Rust cache salting (`crates/engine/src/companion_cache.rs`, `crates/engine/src/native_cache/{mod,tags}.rs`, `crates/lang-rust/src/lib.rs`)**: Stopped auto-injecting manifest/lock files on unrelated changed-file checks, hashed `Cargo.toml`/`clippy.toml` metadata stamps once instead of re-reading every `.rs` source file twice, and avoided redundant full `syn::parse_file` on test-only files or non-control-flow macros (`format!`, `vec!`, `json!`, `tracing::*`, `assert*!`).
- **Process-wide pooled WAL Turso store (`crates/store/src/{pool,schema,store,sync}.rs`)**: Pooled open Turso `Database` handles across repeated reads/writes within a CLI invocation or long-lived MCP server (verified by async inode check) and configured `WAL`, `synchronous = NORMAL`, and `temp_store = MEMORY` pragmas once per connection.
- **Parallel non-compile D1 tracks (`crates/lang-rust/src/build_gate/{mod,extra_tools}.rs`, `crates/lang-go/src/build_gate.rs`, `crates/lang-ts/src/build_gate.rs`)**: Executed independent non-compiling verification steps (`audit`, `vet`, `hakari`, Go/TS lint/typecheck) concurrently alongside serial build-locked steps.

## [0.10.0] - 2026-12-28

### Added

- **MCP tool schema & server codegen via `usage-mcp-bridge = "0.1"` (`unsloppy completions mcp-schema|mcp-rmcp|mcp-rust-sdk`)**: Wired `usage-mcp-bridge` into `crates/cli/src/args/` with typed `CompletionRenderError`, bin-prefixed tool descriptors, and `rmcp` / `rust-mcp-sdk` module generation.
- **Manifest Clippy-lint guard & ANSSI Secure Rust memory rules (`crates/lang-rust/`)**: Added `RUST_MISSING_CLIPPY_LINTS` (verifies root `Cargo.toml` configures `[lints.clippy]` / `[workspace.lints.clippy]`), `RUST_MEM_LEAK` (ANSSI `MEM-LEAK` for `Box::leak`/`Vec::leak`/`String::leak`), and `RUST_UNINIT_MEMORY` (ANSSI `MEM-UNINIT` for `mem::uninitialized()`), plus starter `clippy.toml` (`max-fn-params-bools = 0`) scaffolding in `unsloppy init`, Bevy 0.20 `doctor` guidance, and ANSSI Secure Rust + Microsoft Rust Engineering Practices guidance in `crate_guides.rs` and `ai/skills/rust-review/SKILL.md`.
- **Turso v2 incremental D0 scan cache & tool-probe cache (`crates/store/src/{schema,cache_ops,sync}.rs`, `crates/engine/src/native_cache.rs`)**: Migrated the embedded Turso store to schema v2 with `file_scan_cache` (per-file content-fingerprinted D0 scan caching across Rust, Go, TypeScript, and core rules with `CachePolicy` / `CacheStats`) and `tool_probe_cache` (binary-metadata-keyed tool version caching).
- **Enhanced `unsloppy-mcp` server & `unsloppy_history` tool (`crates/mcp/src/{lib,params,tools,tools_extra,tools_history}.rs`, `crates/scan/src/git_hunks.rs`)**: Added the 16th advertised MCP tool `unsloppy_history` (lists recent Turso runs and optionally diffs the latest two runs for score delta, fixed findings, and newly introduced findings), added `files`, `hunks_only` (`git diff --unified=0` + untracked lines), `fast` (D0 + Turso-cached companions), and `include_details` parameters to `unsloppy_check`, and made `unsloppy_check` `structuredContent` lean by default.

### Changed

- **BeautifulRust Clippy delegation (`crates/lang-rust/`)**: Delegated 16 compiler/Clippy-covered Rust rules (`RUST_DBG_OR_TODO`, `RUST_ALLOW_WITHOUT_REASON`, `RUST_PRINTLN_IN_LIB`, `RUST_RAW_BOOL_PARAM`, `RUST_ALLOW_OVER_EXPECT`, `RUST_BORROWED_OWNED_PARAM`, `RUST_GLOB_IMPORT`, `RUST_UNSAFE_FN_NO_SAFETY_DOC`, `RUST_CHECK_THEN_UNWRAP`, `RUST_LOSSY_MAP_ERR`, `RUST_PUB_REF_OWNED_PARAM`, `RUST_PUBLIC_RESULT_NO_ERRORS_DOC`, `RUST_PUBLIC_MISSING_DEBUG`, `RUST_PUB_STD_INTO_IMPL`, `RUST_AD_HOC_FROM_STR`, `RUST_PUB_REF_OPTION_PARAM`) to drop-in `[lints.rust]`/`[lints.clippy]` + `clippy.toml`, streamlining `RUST_*` from 66 to 53 (122 native D0 rules total) while enforcing Clippy setup via `RUST_MISSING_CLIPPY_LINTS`.
- **Upgraded batch-script remediation helpers (`crates/report/src/batch_script/`, `crates/report/src/batch_hints.rs`)**: Updated Python batch templates to leverage `boltons.fileutils.atomic_save`, `ruamel.yaml`, `msgspec`, `tomlkit`, `ast-grep-py`, `tree-sitter-rust`, `filelock`, `pathspec`, `unidiff`, and `rich` (with stdlib fallback); switched Node/TS templates and verify commands to `bun` / `bunx` with optional `@ast-grep/napi`, `write-file-atomic`, `diff`, `picocolors`, and `ignore`; enhanced shell templates with `rg`, `sponge`, and `lockf` acceleration; and aligned prompt toolkit hints.
- **Faster Linux CI linking with `mold` (`.github/workflows/ci-release.yml`)**: Linux `mbx` CI jobs now install `aqua:rui314/mold@latest` via `mise`, symlink `mold` / `ld.mold` into `$HOME/.local/bin`, and pass `-C link-arg=-fuse-ld=mold` via target-specific Cargo Rustflags.
- **Upgraded `mcp-dock-lib-rs` to `v0.5.0` (`crates/cli/src/cmd_mcp.rs`)**: Migrated `unsloppy mcp` handlers to the v0.5.0 `InstallPlan`, `DockAction`, `execute`, `ServerEntry`, and `StdioSpec` APIs (pinned to `3c4ea68` until published on crates.io).

## [0.9.0] - 2026-12-26

### Added

- **15-crate lower-triangular architecture (`crates/{schema,sys,policy,report,store,scan,engine,lang-rust,lang-go,lang-ts,lang-wire,harnesses,unsloppy,mcp,cli}`)**: Renamed all internal workspace crates to clear domain boundaries, broke all four internal module cycles, and added `unsloppy-store` (`crates/store`).
- **Embedded Turso SQL store (`crates/store`, `turso 0.8.4`)**: Stores verification `runs`, indexed `findings`, and concurrent per-tool `companion_cache` entries outside the repository at `$XDG_CACHE_HOME/unsloppy/store/<repo-hash>.db` so git working trees stay clean while multiple agents scan concurrently.
- **12 BeautifulRust native `RUST_*` AST and rustdoc rules (`crates/lang-rust/src/ast/beautiful_rust.rs`, `crates/lang-rust/src/rules_catalog/idiom_rules.rs`)**: Expanded `RUST_*` from 54 to 66 and total native deterministic D0 rules from 121 to 133 (with `136/136` planted-defect selftest probes): `RUST_DERIVABLE_STRUCT_BOUNDS`, `RUST_CUSTOM_ORD_DERIVED_EQ`, `RUST_PUBLIC_MISSING_DEBUG`, `RUST_ERROR_ENUM_NO_ERROR_IMPL`, `RUST_DOC_EXAMPLE_UNWRAP`, `RUST_PUB_STD_INTO_IMPL`, `RUST_AD_HOC_FROM_STR`, `RUST_DROP_BLOCKING`, `RUST_SENSITIVE_FIELD_DEBUG`, `RUST_ENV_MUTATION_IN_PROD`, `RUST_PUB_REF_OPTION_PARAM`, and `RUST_MISMATCHED_SMART_PTR`.
- **Allocator-backed scanner and SIMD hot-path upgrades (`crates/scan/src/alloc_util.rs`, `crates/scan/src/rules/predicates.rs`)**: Added `bumpalo` thread-local `SCAN_ARENA` with Rust 1.101 `std::alloc::Allocator` generics, `memchr` newline indexing, `aho-corasick` secret prefiltering, and `globset` path matching.
- **Dedicated `--format agent` (`--agent`), deduplicated `--verbose` output, and `--shard N/M` batch waves (`crates/report/src/{render_agent,render_verbose,concurrency,batch_script/}`)**: Added a ninth output format (`--format agent` / `--agent`) emitting zero-ANSI `UNSLOPPY_REPORT v1` briefs with `HOTSPOTS:`, priority-first ordering, per-rule capping with runnable `--rule` recall commands, disjoint multi-agent `--shard N/M` waves, and snippet-verified atomic batch-fix scripts; upgraded `--verbose` to deduplicated box-framed rule cards.
- **Scoped, justified `[[exceptions]]`, glob waivers, and `// unsloppy:allow-file` (`crates/schema/src/{config,glob}.rs`, `crates/policy/src/waiver.rs`, `crates/scan/src/rules/{mod,predicates}.rs`, `crates/engine/src/runner.rs`)**: Uniformly suppresses both native and companion (`DESLOPFY_*`, `DESLOP_PLEASE_*`, `ANTISLOP_*`) rules via `[[exceptions]]` in `unsloppy.toml`, `globset` patterns in `.unsloppy/waivers.json`, and file-scoped `// unsloppy:allow-file <RULE> reason="..."` comments.
- **`cargo-audit`, `cargo-outdated`, and `cargo-nextest` integrations plus `color-eyre` CLI diagnostics**: Wired `cargo-audit` and `cargo-outdated` into `doctor`, `check`, and `gate`, preferred `cargo-nextest` for `rust_test` and CI, fixed `cargo-careful` probing (PATH binary + nightly `rust-src`), and added `color-eyre` error reporting in `crates/cli`.
- **Async `tokio::fs` MCP handlers and polished `unsloppy` facade (`crates/mcp/src/tools_async.rs`, `crates/unsloppy/src/`)**: Added async filesystem handlers in `unsloppy-mcp`, `LazyLock` zero-allocation `Unsloppy::rules()`, `CheckRequest::new()`, `CheckOutcome` accessors (`findings()`, `summary()`, `render_agent()`, `render_verbose()`), `UnsloppyError::Io`, and compile-time `Send + Sync` pins.

### Changed

- **MCP `unsloppy_check` defaults and structured payload (`crates/mcp/src/{lib,params,tools}.rs`)**: `unsloppy_check` on the `rmcp 3.17` stdio server defaults to `format: "agent"` and `verbosity: "verbose"`, and includes `duration_ms` and `next_actions` in `structuredContent`.
- **Removed pre-release legacy `deslop` self-aliases**: Removed legacy `deslop.toml`, `.deslop/`, `DESLOP_*`, `deslop:allow`, and `deslop-guard` self-aliases while keeping external companion integrations (`deslop-please`, `cargo-deslopfy`) intact.
- **MSRV `1.101`, `cargo-nextest` in CI, and faster local builds (`Cargo.toml`, `mise.toml`, `.github/workflows/ci-release.yml`)**: Raised workspace `rust-version` to `1.101`, set `[profile.dev.package."*"]` to `opt-level = 1`, and moved single-unit LTO codegen to `[profile.dist]` so local `cargo install` builds in parallel.

### Fixed

- **Higher-precision static rules (`crates/lang-rust/src/ast/{rules,api_guidelines}.rs`, `crates/scan/src/{walker,rules/mod}.rs`)**:
  - `RUST_RAW_BOOL_PARAM` skips `impl Trait` methods, single-parameter fluent builder toggles returning `Self`/`&mut Self`, and `assert_true`/`assert_false`.
  - `RUST_CATCH_UNWIND_IN_LIB` honors documented `#[expect(clippy::disallowed_methods, reason = "...")]` annotations.
  - `walker.rs` classifies Python `test_*.py` and `*_test.py` files as `FileScope::Test`.
  - `CORE_LARGE_FILE` skips machine-generated artifacts under `completions/` or carrying generator headers (`auto-generated`, `autogenerated`, `@generated`, `do not edit`, `code generated by`).

## [0.8.0] - 2026-12-26

### Added

- **Native Twelve-Factor App (`CORE_12F_*`), hardcoded local path, comment, and library-backed UI/WCAG/copy checks (`crates/scan/src/{twelve_factor,ui_rules,rules}/`)**: Added 23 native first-party D0 rules (`CORE_HARDCODED_LOCAL_PATH`, `CORE_COMMENT_SLOP`, 5 Twelve-Factor rules `CORE_12F_HARDCODED_BACKING_URL` / `CORE_12F_COMMITTED_DOTENV` / `CORE_12F_HARDCODED_SERVER_BIND` / `CORE_12F_DAEMONIZE_OR_PIDFILE` / `CORE_12F_LOGFILE_ROUTING`, plus 16 `UI_*` rules backed by `cssparser`, `csscolorparser`, and `scraper` including `UI_MISSING_IMG_ALT`, `UI_UNLABELED_FORM_CONTROL`, `UI_SKIPPED_HEADING_LEVEL`, `UI_POSITIVE_TABINDEX`, and `UI_TRANSITION_ALL`, bringing native D0 rules to 121) with full planted-defect selftests (`124/124`).
- **IDE & terminal completions via `usage-ide-completions = "0.1"` (`unsloppy completions warp|inshellisense|inshellisense-json|carapace|nushell|warp-workflows`)**: Powered by the standalone published `usage-ide-completions` crate with committed Warp Fig spec (`completions/warp/unsloppy.ts`) and Warp Workflows YAML (`completions/warp/unsloppy-workflows.yaml`).
- **Docs7 documentation site (`docs/docs.json`, `docs/index.mdx`, and componentized `docs/*.mdx`)**: Added Docs7 configuration (`filterSidebar`, `agentSetup`, 4-tab navigation, redirects) and upgraded all 14 guides to Docs7 MDX components (`<Badge>`, `<Card>`, `<Columns>`, `<CodeGroup>`, `<Note>`, `<Tip>`, `<Warning>`, styled Mermaid diagrams), plus `rmcp 3.17` dependency alignment and `mise.toml` + `mr-boxington` CI caching.
- **Rich ANSI human terminal output (`crates/sys/src/style.rs`, `crates/report/src/{render_human,render_batch,render_opts,render}.rs`)**: Added high-contrast semantic badge pills (`ERROR`/`WARN`/`PASS`/`FAIL`/`SKIP`/`BATCH PLAN`), colorized left-rail rule cards (`╭─`/`│`/`╰─`), inline `` `code` `` highlighting, priority breakdown chips, dual-tone score meters, colorized legend items, and automatic shared-`what` deduplication with compact aligned per-file line grouping (`file : lines 12, 45, 89`).
- **Resilient uncompilable-code verification gate (`crates/engine/src/step_exec.rs`, `crates/lang-rust/src/build_gate/mod.rs`)**: Added structured rustc compiler-error detection and extraction (`is_rust_compile_failure`, `count_rust_compile_errors`), keeping non-compiling checks (`static_audit`, `rust_fmt`, `rust_deny`, `rust_machete`, `rust_deslop_please`, `rust_deslopfy`) running in parallel while short-circuiting downstream compile-dependent steps (`rust_test`, `rust_doc`, `rust_kani`, `rust_semver_checks`) cleanly when compilation fails instead of re-compiling repeatedly.
- **Fast pure-Rust `PATH` probing & full parallel check/gate execution (`crates/sys/src/exec.rs`, `crates/engine/src/{runner,companion_tokensave,companion_findings,companion_deslop_please}.rs`, `crates/lang-rust/src/{lib,scan/test_mods,build_gate/mod}.rs`)**: Added `binary_exists_on_path` and process-wide `PATH`-keyed `probe_tool` caching, parallelized `scan_core_filtered` + all language packs + external companions + `tokensave` sub-commands + `collect_cfg_test_module_paths` + `collect_provenance`, and split `run_rust_build_steps` into concurrent non-compile and Cargo-compile tracks.

### Changed

- **Independent `unsloppy` identity (`ai/`, `crates/harnesses/`, `crates/lang-rust/`, `DESIGN.md`, `mise.toml`, `README.md`, `docs/`)**: Renamed all remaining legacy harness/module/task names (`deslop-router` -> `unsloppy-workflow`, `setup-deslop` -> `unsloppy-setup`, `deslop-verifier` -> `unsloppy-auditor`, `deslop-dashboard.html` -> `unsloppy-workbench.html`, `.agents/rules/deslop-guardrails.md` -> `.agents/rules/unsloppy-guardrails.md`, `beautiful_rust.rs` -> `rust_idioms.rs` / `idiom_rules.rs`, `mise.toml` `deslop:*` -> `unsloppy:*`, new geometric `unsloppy` emblem SVG) and clearly documented optional user-installed external CLI companions separately from `unsloppy`'s native engine.

## [0.7.0] - 2026-12-26

### Added
- **Batch Script Generation Helpers (`unsloppy-report::batch_script`)**:
  - New programmatic API (`BatchScriptFormat`, `BatchScriptScope`, `BatchScriptFalsePositives`, `BatchScriptOptions`, `GeneratedBatchScript`, `generate_batch_script`) re-exported from `unsloppy` alongside `CheckOutcome::generate_batch_script` and `Unsloppy::batch_script`.
  - New CLI flags on `unsloppy plan`: `--script <python|node|shell|prompt>`, `--script-scope <all|mechanical-only|blockers-only>`, `--rule <ID>`, `--include-fp`, and `-o/--out <file>`.
  - New `unsloppy_batch_script` MCP tool (bringing the stdio MCP server to 15 tools + 6 guided prompts).
  - Generated Python and Node/Bun scripts separate Wave A (`P0`/`P1` blockers) from Wave B cleanup, isolate manifest/structural files, edit bottom-up (`lines_desc`), preview unified diffs in dry-run mode, preserve file permissions via atomic same-directory temp renames on `--apply`, and run safe mechanical transforms (`RUST_DBG_OR_TODO`, `TS_CONSOLE_IN_PROD`, `GO_FMT_PRINT_PROD`, `RUST_ALLOW_WITHOUT_REASON`) while printing `+-2`-line context for contextual/structural findings.
  - Generated POSIX `/bin/sh` scripts apply safe POSIX single-quote escaping and wave-ordered `nl`/`sed` inspection.
  - Upgraded the Antigravity HTML dashboard (`ai/ui/deslop-dashboard.html`) batch-script generator to match the new wave-ordered, atomic, diff-previewing templates and added `unsloppy_batch_script` to `MCP_CATALOG`.
- **crates.io Release Packaging Readiness**:
  - Renamed all workspace helper packages under the `unsloppy-*` namespace (`unsloppy-schema` through `unsloppy-cli`, keeping `unsloppy` as the primary library facade and `[lib]` crate names unchanged).
  - Replaced the Git dependency on `mcp-dock-lib-rs` with crates.io `mcp-dock-lib-rs = "0.4.3"` and upgraded `usage-rs` / `usage-lib` to `"7.7"`.
  - Added full crates.io package metadata (`description`, `repository`, `homepage`, `documentation`, `readme`, `keywords`, `categories`, `[package.metadata.docs.rs]`) across all 14 workspace crates.
  - Bundled standalone canonical AI assets under `crates/harnesses/assets/ai/` with an automated workspace parity test so `unsloppy-harnesses` packages cleanly outside the monorepo root.
  - Added `scripts/publish-crates.sh` (dry-run `--check` by default) and `mise run package:check` / `mise run doc` tasks.

### Fixed
- `unsloppy dsm` (`load_workspace_graph`) now resolves `[workspace.dependencies]` `package = "..."` aliases and `CORE_BOUNDARY_DAG` (`check_layer_ordering`) now recognizes layer segments on workspace-prefixed crate names such as `unsloppy-core-*` and `unsloppy-pack-*`.
- `concurrency.rs` now treats `unsloppy.toml` as a serial manifest lock alongside `deslop.toml` and `Cargo.toml`.
- `unsloppy plan --md` heading now reads `## unsloppy remediation plan`.

## [0.6.0] - 2026-12-23

- Initial unified `unsloppy` release with 98 deterministic D0 rules, 14-crate lower-triangular DSM, programmatic library crate, `rmcp 3.14` stdio MCP server, `usage-rs` declarative CLI, and full `deslop-please` / `cargo-deslopfy` / `tokensave` / `anti-slop` companion integration.
