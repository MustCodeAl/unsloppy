# `unsloppy` Architecture Specification

`unsloppy` is a deterministic, evidence-based engineering harness, MCP server, and Rust library (`crates/unsloppy`) designed to catch AI-generated code slop, architectural layering drift, supply-chain and concurrency hazards, and dishonest verification before bad code enters git history.

---

## 1. Design Philosophy & Foundational Invariants

1. **Two-Layer Architecture (Abstract Contracts, Not Processes)**: Business invariants, configuration schemas, rule catalogs, and verification receipts live in pure language-agnostic `core-*` crates. Language-specific AST scanners and external tool drivers live behind `core_runner::pack::LanguagePack` in `pack-*` crates, while delivery transports (`mcp-server`, `cli-app`) remain thin adapters at the top of the dependency DAG.
2. **Able to Fail**: Every static rule (`CORE_*`, `RUST_*`, `GO_*`, `TS_*`, `WIRE_*`), build-gate check, and receipt regression probe ships with both a deliberately broken negative fixture proving it fails loudly on defective code and a clean positive fixture proving it stays silent on valid code.
3. **Self-Explanatory Copy ("不言自明")**: Every `RuleSpec`, `Finding` (`what` / `why` / `fix`), CLI `--help` page, error diagnostic, and receipt summary states *what happened*, *why it matters*, and *the exact command or edit that fixes it*—without requiring anyone to read source code.
4. **Honest Verification**: Skipped checks, missing optional tools, active/expired waivers, dirty git working trees, and production `unsafe`/FFI/inline assembly are never concealed behind a green pass. Instead, `VerificationReceipt` marks the run `TAINTED` with explicit `taint_reasons`.

---

## 2. Four Verification Layers & Four Lifecycle Phases

### Verification Layers

| Layer | Name | Latency & Determinism | Purpose |
|---|---|---|---|
| `D0` | **Pure Static** | `< 500ms`, zero AI, zero compiler | Catch anti-cheat suppressions, hardcoded secrets, non-atomic credential writes, cryptic error copy, blocking-in-async, unbounded queues/decompression, architectural DAG violations, and companion findings (`deslop-please`, `cargo-deslopfy`, `tokensave`, `anti-slop`) before compiling. |
| `D1` | **Compiler & Toolchain** | Seconds, deterministic build tools | Run `cargo fmt --check`, `cargo clippy -D warnings` (with `mbx` caching), `cargo nextest` / `cargo test`, `cargo doc` (`RUSTDOCFLAGS="-D warnings"`), `cargo-deny`, `cargo-shear` / `cargo-machete`, `deslop-please`, `cargo-deslopfy`, `cargo-audit`, `cargo-hakari`, `cargo-vet`, `cargo-geiger`, `cargo-semver-checks`, `gofmt`, `go vet`, `mygo vet`, `go test -race`, `golangci-lint`, `deadcode`, `go-arch-lint`, `govulncheck`, `capslock`, `tsc`, `oxlint`/`biome`/`eslint`, `knip`, and `zizmor`. |
| `D2` | **Runtime & Formal** | Seconds–minutes | Bound runtime correctness and formal guarantees: `cargo-kani` bounded model checking, `cargo-llvm-cov` coverage thresholds, `cargo-careful` std debug UB checks, `cargo-mutants` mutation testing, `cargo-anneal` Lean 4 proof obligations, `rust-anything` / `fast-anything`, Go `nilaway`, and TypeScript `tla-ts` state-machine verification. |
| `A1` | **AI Cognitive & Copy Clarity** | Pre-PR review | Audit architectural intent, deletion-first simplification, cross-boundary semantics, UI/copy slop (`anti-slop` `audit-*.md` + `DESIGN.md`), and whether every user-facing message is immediately self-explanatory (`unsloppy ai review-copy`). |

### Lifecycle Phases

1. **`init` / `doctor`**: Onboard a repository (`unsloppy init [--apply]`) and diagnose environment health (`unsloppy doctor`) using system-toolchain probing (`probe_system_tool`) for `rustc`/`cargo`, `mr-boxington` (`mbx`), conflicting `RUSTC_WRAPPER` settings, `mise`, `deslop-please >= 0.3.0`, `cargo-deslopfy >= 0.5.0`, `tokensave`, `anti-slop`, and language linters.
2. **`pre-commit`**: Execute `D0` fast static checks (`unsloppy check --changed --strict` or `unsloppy pre-commit`) on every edit or commit, rendering a 10-cell visual score meter (`[████████░░]`), inline `ERROR` code snippets, and a hotspot-ranked Batch-Fix Plan.
3. **`post-build`**: Execute `D0` + `D1` (`unsloppy gate --phase post-build --receipt .unsloppy/receipt.json`) after compiling, emitting step badges (`[PASS    ]`, `[DEGRADED]`, `[FAIL    ]`), a Gate Summary (`passed · degraded · failed · total ms`), and an atomic verification receipt.
4. **`pre-pr`**: Execute `D0` + `D1` + `D2` (`unsloppy gate --phase pre-pr --receipt .unsloppy/receipt.json`), compare base vs. head receipts (`unsloppy inspect --diff base.json head.json`), verify AI harness parity (`unsloppy ai sync --check`), and run `A1` clarity review before merging.

---

## 3. Strictly Layered 5-Layer Lower-Triangular Crate Graph (14 Crates)

`unsloppy` is organized as a **14-crate Cargo workspace** (`edition = "2024"`, `rust-version = "1.100"`, `unsafe_code = "forbid"`). Dependencies flow strictly downward across five layers (`layer_order = ["core", "pack", "ai", "mcp", "cli"]`) and strictly earlier within `crate_order` in `unsloppy.toml`—never sideways between `pack-*` siblings and never upward.

```mermaid
flowchart TD
  subgraph L4["Layer 4: CLI Binary (cli)"]
    cli["cli-app (unsloppy bin · mimalloc · usage-rs 7.6 · mcp-dock-lib-rs v0.4.0)"]
  end

  subgraph L3["Layer 3: MCP Transport (mcp)"]
    mcp["mcp-server (rmcp 3.14 stdio · spawn_blocking · 14 tools · 6 prompts)"]
  end

  subgraph L2["Layer 2: Cognitive Harness & Facade (ai / facade)"]
    unsloppy["unsloppy (programmatic Rust API facade)"]
    ai["ai-harness (ai/ catalog · sync · hooks · review_packet)"]
  end

  subgraph L1["Layer 1: Language & Boundary Packs (pack)"]
    prust["pack-rust (54 rules · syn AST · D1/D2 · deps · timings · crate_context)"]
    pgo["pack-go (18 rules · tree-sitter-go AST · .go-arch-lint.yml · D1/D2)"]
    pts["pack-ts (11 rules · oxc_parser AST · ts_layer_order · tla-ts · D1/D2)"]
    pwire["pack-wire (4 cross-language contract rules)"]
  end

  subgraph L0["Layer 0: Language-Agnostic Core (core)"]
    runner["core-runner (LanguagePack trait · companions · selftest · orchestrator)"]
    scanner["core-scanner (parallel walker · 11 CORE_* rules · DSM · alloc_util)"]
    receipt["core-receipt (taint builder · inspect --diff · 8 renderers · SARIF)"]
    ratchet["core-ratchet (monotonic debt ratchets · waiver validation)"]
    io["core-io (atomic_write · 8 MiB bounded exec · probe_system_tool · anstream)"]
    contract["core-contract (schemas · 6-layer config · custom_rule · FNV-1a-64 · UTC)"]
  end

  cli --> mcp
  cli --> unsloppy
  cli --> ai
  cli --> prust
  cli --> pgo
  cli --> pts
  cli --> pwire
  cli --> runner

  mcp --> ai
  mcp --> prust
  mcp --> runner
  mcp --> receipt
  mcp --> scanner

  unsloppy --> ai
  unsloppy --> prust
  unsloppy --> pgo
  unsloppy --> pts
  unsloppy --> pwire
  unsloppy --> runner
  unsloppy --> receipt
  unsloppy --> scanner

  ai --> io
  ai --> contract

  prust --> runner
  prust --> scanner
  prust --> ratchet
  prust --> io
  prust --> contract

  pgo --> runner
  pgo --> scanner
  pgo --> io
  pgo --> contract

  pts --> runner
  pts --> scanner
  pts --> ratchet
  pts --> io
  pts --> contract

  pwire --> runner
  pwire --> scanner
  pwire --> contract

  runner --> receipt
  runner --> scanner
  runner --> ratchet
  runner --> io
  runner --> contract

  scanner --> ratchet
  scanner --> io
  scanner --> contract

  receipt --> io
  receipt --> contract

  ratchet --> io
  ratchet --> contract
```

### Complete 14-Crate Inventory (Exact `crate_order`)

| Order | Crate | Layer | Key Types & Responsibilities | Direct Workspace Dependencies |
|---:|---|---|---|---|
| 1 | `core-contract` | `core` | Typed domain schemas (`Finding`, `RuleSpec`, `RuleProbe`, `Waiver`, `VerificationReceipt`, `CodeAssumptions`, `AuditSummary`, `TestCounts`, `RepoConfig`, `RustFeatureSelection`, `Phase`, `Layer`, `Lang`, `Severity`, `OutputFormat`), 6-layer config loader (`load_repo_config_with_sources`), `[[custom_rules]]` parser (`#[serde(deny_unknown_fields)]`), `fnv1a_64_hex`, UTC ISO-8601 date/expiry math. | _(none — leaf crate: `serde`, `toml`)_ |
| 2 | `core-io` | `core` | Symlink-safe OS & process boundary: `atomic_write` (sibling temp + fsync + rename), `normalize_rel_path`, terminal ANSI/bidi sanitization (`sanitize_terminal_text`), `Style` / `Tone` / `ColorChoice` (`anstream` + `anstyle` 16-color SGR), bounded subprocess runner (`run_command_bounded`, `8 MiB` dual-pipe draining, `wait_timeout`), `probe_tool`, and `probe_system_tool`. | _(none — leaf crate: `anstream`, `anstyle`, `wait-timeout`)_ |
| 3 | `core-ratchet` | `core` | Monotonic debt ratchet evaluator (`RatchetBaseline`, `RatchetReport`, `evaluate_ratchet`, `tighten_baseline` with stale-path failure & suspect drop-to-zero guard when tools degrade), anti-trivial-reason waiver validation (`validate_reason`, `InlineWaiver`, `apply_waivers`, `load_project_waivers` with `.unsloppy/waivers.json` + `.deslop/waivers.json` fallback). | `core-contract`, `core-io` |
| 4 | `core-receipt` | `core` | Tamper-evident receipt builder (`ReceiptInput`, `GitDirtyState`, `build_receipt`, `collect_taint_reasons`), monotonic regression differ (`ReceiptDiff`, `diff_receipts`), finding organizer (`GroupBy`, `classify_finding`, `build_facets_summary_json`), hotspot-ranked `BatchEditHint` & `concurrency_plan`, and 8 output renderers (`human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif` 2.1.0, `github`). | `core-contract`, `core-io` |
| 5 | `core-scanner` | `core` | Symlink-safe parallel file walker (`ignore::WalkBuilder`, `ScannedFile` with lazy `OnceLock` text cache, `DEFAULT_SKIP_DIRS` including `.tokensave`, `.unsloppy`, `.deslop`, `target`, `node_modules`), `alloc_util` (`LineIndex<A>`, `collect_lines_in`, `read_bounded_bytes_in`), 11 universal `CORE_*` rules (`CORE_RULES`), GitHub Actions YAML security checks (`gha`), workspace root discovery (`WorkspaceRoots`), and 14×14 `unsloppy dsm` coupling/DAG enforcement (`DsmReport`, `build_dsm`, `CrateMetrics`, `CORE_BOUNDARY_DAG`). | `core-contract`, `core-io`, `core-ratchet` |
| 6 | `core-runner` | `core` | `LanguagePack` trait (`scan_static -> PackScan`, `run_build_steps`, `doctor_probes`, `init_actions`, `collect_provenance`), `check`/`gate`/`doctor`/`init` orchestrator (`run_check`, `run_gate`, `run_doctor`, `run_init`), unified companion ingestion (`deslop-please >= 0.3.0`, `cargo-deslopfy >= 0.5.0`, `tokensave`, `anti-slop`, Rust ecosystem & deep tools), deduplicated `doctor` & `selftest` runners (`run_selftest`, `SelftestReport`). | `core-contract`, `core-io`, `core-ratchet`, `core-receipt`, `core-scanner` |
| 7 | `pack-rust` | `pack` | `RustPack`: flagship 54-rule static scanner (`RUST_RULES`), `syn` + `proc-macro2` AST & lexical fallback hybrid, `Cargo.toml`/`Cargo.lock` manifest & duplicate semver/git/feature analyzer (`deps`), offline `crate_context` & `$CARGO_HOME/registry/src` `pub` API extractor (`local_api`), `cargo build --timings` parser (`timings`), `RustFeatureSelection`- & `rust_target`-aligned `D1`/`D2` gate (`build_gate` + `extra_tools` + `mbx` caching), `doctor_init`, and `doctor_cache` (`mbx`, `RUSTC_WRAPPER`, `kache`/`sccache`, git worktree cache). | `core-contract`, `core-io`, `core-ratchet`, `core-scanner`, `core-runner` |
| 8 | `pack-go` | `pack` | `GoPack`: 18 static D0 rules (`GO_RULES`), `tree-sitter-go` AST + lexical fallback hybrid (reactive UI goroutine/signal checks, HTTP handler/body/timeout checks, loop `defer`/`time.After`), `.go-arch-lint.yml` v3 import-boundary checker across root & nested Go modules, `D1`/`D2` gate (`gofmt`, `go vet`, `mygo vet`, `go test -tags ios`, `go test -race`, `golangci-lint`, `deadcode`, `go-arch-lint`, `govulncheck`, `deslop-please`, `nilaway`, `capslock`), `doctor_init`. | `core-contract`, `core-io`, `core-scanner`, `core-runner` |
| 9 | `pack-ts` | `pack` | `TypeScriptPack`: 11 static D0 rules (`TS_RULES`), `oxc_parser` AST + `oxc_allocator` thread-local arena + lexical fallback hybrid, `ts_layer_order` module boundary checker (`arch_boundary` resolving `./`, `../`, `@/`, `~/`), `D1` (`tsc`, `oxlint`/`biome`/`eslint`, `knip`, `deslop-please`), `D2` (`tla-ts` over `*.tla.{ts,tsx,mts,js,mjs}`, `*.tla`+`.cfg`, or `ts_tla_specs`), `doctor_init`. | `core-contract`, `core-io`, `core-ratchet`, `core-scanner`, `core-runner` |
| 10 | `pack-wire` | `pack` | `WirePack`: 4 cross-language contract rules (`WIRE_EXHAUSTIVE_DESTRUCTURE`, `WIRE_STRINGLY_JSON_SCRAPE`, `WIRE_RAW_RPC_CALL`, `WIRE_ORPHAN_EVENT_TOPIC`) enforcing DTO destructuring and RPC/event parity between Rust/Go backends and TypeScript frontends. | `core-contract`, `core-scanner`, `core-runner` |
| 11 | `ai-harness` | `ai` | Canonical `ai/` Markdown catalog (`SKILLS`, `AGENTS`, `PRINCIPLES_MD`, `EVAL_RUBRIC_MD`, `ANTIGRAVITY_DASHBOARD_HTML`), deterministic generator & drift checker (`sync_harnesses`, `SyncMode::Write|Check`) emitting Antigravity/Claude/Codex/Cursor plugin trees and `.agents/` discovery manifests, idempotent hook installer (`install_hooks` for `claude`, `codex`, `cursor`, `antigravity`, `git`), and blinded copy-clarity packet builder (`review_packet`). | `core-contract`, `core-io` |
| 12 | `unsloppy` | `facade` | Ergonomic programmatic Rust library API (`Unsloppy`, `CheckRequest`, `CheckOutcome`, `GateRequest`, `UnsloppyError`) bundling `ALL_PACKS` (`RustPack`, `GoPack`, `TypeScriptPack`, `WirePack`) for `xtask` runners and integration tests without spawning a subprocess. See [`docs/LIBRARY_API.md`](LIBRARY_API.md). | `ai-harness`, `core-contract`, `core-receipt`, `core-runner`, `core-scanner`, `pack-go`, `pack-rust`, `pack-ts`, `pack-wire` |
| 13 | `unsloppy-mcp-server` | `mcp` | Official `rmcp` `3.14` stdio MCP server (`UnsloppyMcpServer`, `#[tool_router]`, `#[prompt_router]`, `schemars` schemas, `spawn_blocking` isolation) exposing 15 `unsloppy_*` tools and 6 guided prompts. Waivers stay strictly human-only in the CLI. | `ai-harness`, `core-contract`, `core-receipt`, `core-runner`, `core-scanner`, `pack-rust` _(dev: `pack-go`, `pack-ts`, `pack-wire`)_ |
| 14 | `unsloppy-cli` | `cli` | `unsloppy` binary entrypoint (`#[global_allocator] static GLOBAL: mimalloc::MiMalloc`), vertical-sliced command handlers (`cmd_*`), declarative `usage-rs` `7.7` parser (`args/*`, `unknown_flags = "error"`, shell completions, man page, Usage KDL spec), `mcp-dock-lib-rs` `0.4.3` 46-client MCP registration/drift inspector, and `install`/`upgrade`/`uninstall` lifecycle manager. | `ai-harness`, `core-contract`, `core-io`, `core-ratchet`, `core-receipt`, `core-scanner`, `core-runner`, `mcp-server`, `pack-rust`, `pack-go`, `pack-ts`, `pack-wire` |

---

## 4. Internal Pipelines & Performance Architecture

### 4.1 Hybrid AST + Automatic Lexical Fallback Pipeline

Each language pack parses source files using a real compiler-grade parser in leaf crates so comments, strings, multi-line signatures, and test-only blocks never produce naive regex false positives—while guaranteeing resilience on partially edited files:

- **`pack-rust` (`syn` + `proc-macro2` `span-locations`)**:
  - Parses each `.rs` file once via `syn::parse_file`.
  - `ast/regions`: Classifies `#[cfg(test)]` / `#[cfg(all(test, ...))]` (excluding `not(test)`), `#[*::test]` attributes, and `impl Drop` blocks.
  - `ast/rules`, `ast/beautiful_rust`, `ast/api_guidelines`, `ast/async_rules`: Evaluates multi-line signatures, `static mut`, `pub unsafe fn` `# Safety` docs, `get_` getters, weak library errors (`Result<_, String>`), public `Rc`/`RefCell`/`dyn Any`, `&String`/`&Vec`/`&PathBuf`/`&Box` params, `*Builder` `with_*` setters, `catch_unwind` in libs, silent `.ok();`, public `Result` missing `# Errors`, lock-across-`.await`, blocking I/O in async, and `reqwest` client timeouts/unbounded `to_bytes`.
  - `ast/utf8_slice`: Guards byte-index slicing on `&str`/`String` against panicking mid-UTF-8 codepoints.
  - `ast/macro_descent`: Bounded best-effort descent into container macros (`cfg_if!`, `select!`, `join!`, item/statement wrappers) without invoking `cargo expand` (non-container `macro_rules!` bodies and custom DSL macros remain covered by lexical rules).
  - `local_api/surface`: Extracts a crate's real `pub` API surface offline (with one-level `pub mod` descent) for `unsloppy ai crate-context --crate <name>`.
  - `scan/manifest.rs`: Intentionally stays lexical so `Cargo.toml` findings (`RUST_WILDCARD_DEP`, `RUST_MISSING_WORKSPACE_LINTS`, etc.) preserve exact TOML line numbers.
- **`pack-ts` (`oxc_parser`)**:
  - Parses `.ts`/`.tsx`/`.mts`/`.js`/`.jsx` into `oxc_ast` and visits nodes for `TS_EXPLICIT_ANY`, `TS_EMPTY_CATCH`, scope-bounded `TS_ASYNC_NO_AWAIT`, `TS_VOIDED_PROMISE`, `TS_CONSOLE_IN_PROD`, `TS_JSON_DEEP_CLONE`, `TS_SORT_NO_COMPARATOR`, and `TS_HARDCODED_FALLBACK_SECRET`, paired with raw-line `TS_SUPPRESSION_NO_REASON` and `arch_boundary` (`ts_layer_order`).
- **`pack-go` (`tree-sitter-go`)**:
  - Parses `.go` into concrete syntax trees for scope-accurate `GO_DEFER_IN_LOOP` and `GO_TIME_AFTER_IN_LOOP` (resetting loop depth inside nested closures), per-function `GO_UNREAD_CMD_PIPE` and `GO_TICKER_NO_STOP`, multi-line HTTP handler `GO_BG_CONTEXT_IN_HANDLER`, `GO_IGNORED_ERROR`, `GO_PROD_PANIC`, `GO_OS_EXIT_IN_LIB`, `GO_HTTP_DEFAULT_CLIENT`, `GO_HTTP_CLIENT_NO_TIMEOUT`, `GO_UNBOUNDED_HTTP_READ`, `GO_UNBOUNDED_EXEC_COMMAND`, `GO_ERRORF_NO_WRAP`, `GO_SQL_STRING_CONCAT`, `GO_SILENT_RECOVER`, and background goroutine UI/signal mutation checks.
- **Automatic Lexical Fallback**: Whenever `syn::parse_file`, `oxc_parser`, or `tree-sitter-go` encounters syntax errors or incomplete edits in a work-in-progress file, the pack returns `None` from its AST pass and transparently falls back to its line-oriented lexical scanner (`scan::source` / `scan_source`) without aborting `D0` checks.

### 4.2 Allocator Strategy, Arena Reuse & Release Profile

- **`mimalloc` Global Allocator**: `crates/cli-app/src/main.rs` sets `#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc` (zero `unsafe` in workspace crates) for low-contention allocation across Rayon and Tokio worker threads.
- **Rust 1.100 `std::alloc::Allocator` Arenas (`core-scanner::alloc_util`)**:
  - `LineIndex<A: Allocator = Global>` maps UTF-8 byte offsets to 1-based line numbers using a pre-sized `Vec<usize, A>` (`AVG_BYTES_PER_LINE = 40`) via `Vec::with_capacity_in` and `partition_point`.
  - `collect_lines_in<A: Allocator>` and `read_bounded_bytes_in<A: Allocator>` parameterize line splitting and bounded file reads (`16 MiB` source cap, `2 MiB` agnostic cap) over caller-provided allocators.
- **Thread-Local Parser & Arena Reuse**:
  - `pack-ts` stores a `thread_local! { static TS_ALLOCATOR: RefCell<Allocator> }` (`with_ts_allocator`), calling `alloc.reset()` before and after each file parse so Rayon workers reuse arena slabs without repeated OS allocations.
  - `pack-go` similarly reuses a thread-local `tree_sitter::Parser` across Rayon workers.
- **Zero-Allocation Hot Paths**: `classify_scope` and `resolve_path_layer` inspect path segments directly without temporary heap `String`/`Vec` allocations, and `ScannedFile` caches UTF-8 text lazily once via `Arc<OnceLock<Option<String>>>`.
- **Release Profile**: Root `Cargo.toml` compiles release binaries with `lto = "thin"`, `codegen-units = 1`, `panic = "abort"`, and `strip = "symbols"`.

### 4.3 `rmcp 3.14` Stdio Server & `spawn_blocking` Isolation

`crates/mcp-server` implements `rmcp::handler::server::ServerHandler` on `UnsloppyMcpServer`:
- **Declarative Routing & Schemas**: Uses `#[tool_router]` and `#[prompt_router]` with `schemars`-generated `inputSchema` and `outputSchema` (`attach_output_schema`) plus `ToolAnnotations` (`readOnlyHint`, `destructiveHint`, `idempotentHint`).
- **Dual Payload Responses**: Every tool returns both human-readable text in `content[0].text` and typed JSON in `structuredContent`.
- **Async / Blocking Isolation**: All 14 `unsloppy_*` tools perform synchronous filesystem traversal, Rayon parallel AST scanning, or bounded subprocess orchestration. `UnsloppyMcpServer::run_blocking` clones `Arc<[&'static dyn LanguagePack]>` and `Arc<[(String, String)]>` (dynamically rendered CLI help pages) and executes the tool inside `tokio::task::spawn_blocking`, keeping the `rmcp` Tokio stdio JSON-RPC transport responsive and isolating worker panics into structured `ErrorData::internal_error`.
- **Human-Only Waivers**: `unsloppy_waive` is intentionally excluded from the MCP toolset (`waive_blocked_result` enforces human-only invocation via `unsloppy waive` in the CLI).

### 4.4 System-Toolchain Probing (`probe_system_tool`) & Bounded Subprocesses

- **Toolchain Isolation (`core-io::exec`)**: `probe_system_tool` removes `RUSTUP_TOOLCHAIN` and `MISE_RUST_VERSION` and spawns probes outside repository-local `rust-toolchain.toml` overrides so `unsloppy doctor` accurately inspects the system Rust toolchain (`rustc`, `cargo`, `rustfmt`, `cargo-clippy`, `cargo-shear`, `cargo-nextest`, `deslop-please`, `cargo-deslopfy`, etc.) without triggering unintended toolchain downloads.
- **Bounded Execution (`run_command_bounded`)**: Every external tool runs with `Stdio::null()` stdin, simultaneous dual-thread stdout/stderr draining capped at `8 MiB` (`MAX_PIPE_BYTES`), strict wall-clock timeouts via `wait-timeout` (`UNSLOPPY_GATE_TIMEOUT_SECS`, default `600s` for gate steps), child process kill on timeout, and `sanitize_terminal_text` stripping ANSI/bidi control sequences.

### 4.5 Receipt Tainting, Lockfile Hashes & Regression Diffing

`core-receipt::builder::build_receipt` builds an atomic `.unsloppy/receipt.json` (`schema_version: 1`) capturing:
- **Git & Provenance State**: `generated_at`, `git_head`, `git_dirty`, `toolchain_versions` (`rustc`, `cargo`, `deslop-please`, `cargo-deslopfy`, `mbx`, `go`, `bun`/`node`, `tla`, deep Rust tools), and **`lockfile_hashes`** (FNV-1a-64 hex digests of `Cargo.lock`, `go.sum`, `bun.lock`, `package-lock.json`, `pnpm-lock.yaml` across root and nested workspaces).
- **8 Automatic Taint Triggers (`tainted: true`)**:
  1. Non-empty `skipped_steps` (`--skip` or `--only`)
  2. Non-empty `degraded_steps` (missing optional tool or missing config such as `deny.toml` / `.go-arch-lint.yml`)
  3. Active waivers (`assumptions.waived_count > 0`)
  4. Expired waivers (`assumptions.expired_waivers > 0`)
  5. Dirty working tree (`git_dirty == true`)
  6. Production `unsafe` blocks (`assumptions.unsafe_blocks > 0`)
  7. Production `extern` FFI boundaries (`assumptions.ffi_externs > 0`)
  8. Production inline assembly (`assumptions.inline_asm > 0`)
- **Monotonic Regression Diffing (`unsloppy inspect --diff`)**: `diff_receipts` compares `base` vs. `head` and exits `2` (`regressed: true`) on any failing head step, `clean -> tainted` transition, increase in active/expired waivers, `#[allow]` attributes, `unsafe`/FFI/asm, skipped/degraded steps, audit errors/warnings, **test count shrinkage** (`head.tests.passed < base.tests.passed`), **`#[ignore]` creep** (`head.tests.ignored > base.tests.ignored`), or newly introduced runtime capability surfaces (`exec`, `network`, `ffi_cgo`, `dynamic_eval`).

### 4.6 Lower-Triangular DSM & `crate_order`

`core-scanner::dsm::build_dsm` parses workspace `Cargo.toml` manifests and computes a $N \times N$ Dependency Structure Matrix alongside per-crate afferent coupling ($C_a$), efferent coupling ($C_e$), and instability ($I = C_e / (C_a + C_e)$). Both `unsloppy dsm` and `D0` rule `CORE_BOUNDARY_DAG` enforce that every internal edge `matrix[i][j]` satisfies `j < i` for `crate_order` and respects `layer_order`, keeping the 14×14 matrix strictly lower-triangular with zero cycles.

### 4.7 Live `101/101` Planted-Defect `selftest` & Mutation Coverage

- **Live `unsloppy selftest` (`101/101`)**: `crates/core-runner/src/selftest.rs` creates an isolated scratch directory, writes paired `broken/` and `clean/` file trees for every registered rule and regression probe, runs `run_check` / `diff_receipts`, and asserts every broken tree triggers its exact `expected_check` while every clean tree passes without false positives:
  - **11** `CORE_*` planted fixtures (`PLANTED_FIXTURES` in `selftest_fixtures.rs`)
  - **87** pack `RuleProbe` pairs (**54** Rust + **18** Go + **11** TypeScript + **4** Wire)
  - **3** receipt regression probes (`run_receipt_regression_probe`, `run_test_shrink_probe`, `run_capability_creep_probe`)
- **Mutation Testing**: `.cargo/mutants.toml` configures `cargo mutants` across trust-core and Rust AST modules (`--with mutants` in `unsloppy gate`).

---

## 5. Dependency Policy

External dependencies are selected strictly by evidence (`serde`, `serde_json`, `toml`, `ignore`, `rayon`, `wait-timeout`, `syn`, `proc-macro2`, `thiserror`, `rmcp`, `tokio`, `usage-rs`, `mcp-dock-lib-rs`, `anstream`, `anstyle`, `mimalloc`, plus leaf-only `oxc_*` in `pack-ts` and `tree-sitter`/`tree-sitter-go` in `pack-go`). Every dependency passes `cargo-deny` permissive-license and advisory checks (`deny.toml`) and sits at the lowest crate layer that needs it so heavy parsers and CLI dependencies never leak into `core-contract` or `core-scanner`.

---

## 6. Related Documentation

- [`docs/RULES_CATALOG.md`](RULES_CATALOG.md) — Complete catalog of all 98 deterministic D0 rules (`CORE_*`, `RUST_*`, `GO_*`, `TS_*`, `WIRE_*`)
- [`docs/CONFIGURATION.md`](CONFIGURATION.md) — 6-layer precedence, all 18 TOML keys, `[[custom_rules]]`, and `UNSLOPPY_*` env vars
- [`docs/RECEIPTS_AND_GATES.md`](RECEIPTS_AND_GATES.md) — All gate step IDs, `VerificationReceipt` schema, 8 taint triggers, and waiver governance
- [`docs/MCP_SERVER.md`](MCP_SERVER.md) — `rmcp 3.14` stdio server, 14 tools, 6 prompts, and `mcp-dock-lib-rs` 46-client catalog
- [`docs/LIBRARY_API.md`](LIBRARY_API.md) — Embedding `crates/unsloppy` in `xtask` and Rust test harnesses
