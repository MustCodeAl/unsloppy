# `unsloppy`

A lean, high-performance Rust engineering harness that stops AI-generated code slop, API guideline regressions, architectural drift, security hazards, and dishonest verification across **Rust**, **Go**, **TypeScript**, and cross-language backend↔frontend contracts.

## What Makes It Different

1. **Lean, Evidence-Based Dependencies & Pure Safe Rust**: Uses audited permissive crates with measurable correctness or speed wins ([`rmcp`](https://github.com/modelcontextprotocol/rust-sdk) `3.14` with `macros`/`schemars` for the stdio MCP server, [`usage-rs`](https://usage.jdx.dev/rust/) `7.6` for declarative CLI parsing, `ValueEnum`, `ArgGroup`, `Config`, dynamic help, shell completions, and Usage KDL specs, and `anstream` + `anstyle` `1.0` for `NO_COLOR`/`CLICOLOR`/TTY-safe terminal colors), keeps our own codebase `#![forbid(unsafe_code)]`, enforces a strict lower-triangular crate DSM, targets the system Rust **1.100+** toolchain (`edition = "2024"`, `style_edition = "2024"`, no pinned `rust-toolchain.toml` download), uses `mimalloc` + stabilized `std::alloc::Allocator` and thread-local `oxc_allocator` arenas for fast scanning, and compiles cleanly with ThinLTO.
2. **Four Verification Layers**:
   - **`D0` (Pure Static, sub-second / `< 500ms`, zero compiler or AI)**: 98 deterministic rules across `CORE_*` (11), `RUST_*` (54) (including BeautifulRust + Rust API Guidelines R1–R50 AST checks), `GO_*` (18, including root & nested monorepo `.go-arch-lint.yml` v3 checks, background UI mutations & render-body signal writes), `TS_*` (11), and `WIRE_*` (4), plus GitHub Actions template-injection/permission/macOS-tarball audits, Rust UTF-8 byte-slice, HTTP client timeout, unbounded `to_bytes` & AST regex guards, TS double-cast & `ts_layer_order` boundaries, `[[custom_rules]]`, per-language `max_prod_file_lines_by_lang`, and strict `unsloppy.toml` (with seamless legacy `deslop.toml` read fallback) crate-layer boundaries.
   - **`D1` (Compiler & Toolchain)**: Integrates feature-aligned `cargo fmt`/`clippy`/`test`/`nextest`/`doc` (`RUSTDOCFLAGS=-D warnings`)/`cargo-deny`/`cargo-shear` (`cargo-machete` fallback)/`deslop-please` (v0.3.0+ across Rust/Go/TS + multi-language `check`)/`cargo-deslopfy` (v0.5.0+ with `--changed-since` & baseline tracking)/`cargo-semver-checks`, `gofmt`/`go vet`/`mygo vet`/`go test -race`/`golangci-lint`/`deadcode`/`go-arch-lint`/`govulncheck`/`capslock`, `zizmor`, and `tsc`/`oxlint`/`biome`/`eslint`/`knip`.
   - **`D2` (Runtime & Formal)**: Bounded resource limits, race tests, `nilaway` (`PrePr`), target-triggered `rust_kani` (`#[kani::proof]`) and `ts_tla` (`tla-ts` over `*.tla.{ts,tsx,mts,js,mjs}`, `*.tla`+`.cfg`, or workspace-relative `ts_tla_specs` in `unsloppy.toml`, honoring `exclude_dirs` and failing loudly on missing paths), `unsloppy selftest` live planted-defect verification, and **Able-to-fail** (proven to fail loudly on a real broken example before trusting a pass) formal/invariant checks with sync-commit drift tracking.
   - **`A1` (AI Cognitive & Copy Clarity)**: Concise engineering principles, 3-layer Rust metacognition & review/port playbooks, offline crate-context generation (`unsloppy ai crate-context`), deletion-first audits, blinded evaluation hygiene, multi-harness plugin generation (10 skills + Google Antigravity `.agents/` rules & discovery manifests), and an independent third-party `copy-clarity-reviewer` subagent.
3. **First-Class Toolchain & Agent Integrations**:
   - **[`deslop-please`](https://github.com/Miki000000/deslop-please) (v0.3.0+)**: Fully integrated across `unsloppy check` (`--json`, all 7 lints: `module-cycle`, `tangle`, `field-leak`, `shallow-module`, `wide-directory`, `long-file`, `time-in-test`, all 8 supported languages, `disabled_rules` -> `--ignore`, Rust feature/target flags, `.deslop-please.allow` + `fixed_allowed` hints), `unsloppy gate` (`rust_deslop_please`, `go_deslop_please`, `ts_deslop_please`), `unsloppy doctor` (`>= 0.3.0` version probe), and receipt provenance.
   - **[`deslopfy`](https://github.com/Miki000000/deslopfy) (v0.5.0+)**: Integrated across `unsloppy check` (`--format json`, `--changed-since HEAD` on `--changed`, `deslopfy-baseline.toml` stale-baseline deltas, `disabled_core` reasons), `unsloppy gate` (`rust_deslopfy` with stale-baseline diagnostics & core-warning surfacing), `unsloppy doctor` (`>= 0.5.0` version probe), and receipt provenance.
   - **[`mr-boxington` (`mbx`)](https://mr-boxington.jdx.dev/setup) & [`mise`](https://mise.jdx.dev)**: Shared Cargo build-cache integration across worktrees, projects, and CI (`mbx doctor` health probe, `RUSTC_WRAPPER` conflict detection, receipt provenance), `mise` toolchain detection, and first-class `mise` installation (`mise use -g github:MustCodeAl/unsloppy` or `contrib/mise/unsloppy`).
   - **[`tokensave`](https://github.com/tokensave-dev/tokensave-cli)**: Semantic code-graph MCP & CLI companion—`.tokensave/` is skipped by the D0 scanner, probed in `unsloppy doctor`, shown in `unsloppy mcp status`, and bundled via `unsloppy mcp print --with-tokensave`.
   - **[`anti-slop`](https://github.com/miqdadbadjuber/anti-slop) (v4.1+)**: A1 UI, copywriting, accessibility (40 rules `R-01..R-40` + `contrast-check.py`), mobile-layout, and code-comment slop filter—ingests `anti-slop/audit-*.md`, checks UI/web projects for `DESIGN.md` (`ANTISLOP_R_37`), and probes plugin version, saved mode, and contrast checker in `unsloppy doctor`.
   - **[`usage-rs`](https://usage.jdx.dev/rust/) `7.6` + `anstream` `1.0`**: Declarative typed CLI parsing with strict unknown-flag rejection, built-in shell completions (`unsloppy completions <shell>`), Usage KDL spec export (`unsloppy spec` / `unsloppy usage`, verified against `completions/unsloppy.usage.kdl`), and `--color auto|always|never` terminal output.
4. **Honest Verification Receipts & Capability Guard**: Missing optional tools mark the run `DEGRADED` and mark `.unsloppy/receipt.json` `TAINTED`. Active waivers, expired waivers, uncommitted git trees, and unverified `unsafe` blocks also taint the receipt, while static runtime capability surfaces (`exec`, `network`, `ffi_cgo`, `dynamic_eval`) catch unexpected capability creep in `unsloppy inspect --diff`.
5. **Self-Explanatory Copy & Terminal-Native Styling**: Every rule, error, CLI help page, and receipt prints **What failed**, **Why it matters**, and **Exact Fix instructions**, styled with standard 16-color `anstyle` codes routed through `anstream` (respecting `--color`, `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, and TTY detection).

## Install & Quickstart

```bash
# Option 1: Install prebuilt release binary via mise (recommended)
mise use -g github:MustCodeAl/unsloppy
# Or link the bundled mise plugin directly:
mise plugins link unsloppy ./contrib/mise/unsloppy && mise use -g unsloppy@0.6.0

# Option 2: Install from source with your system Cargo/rustc (Rust 1.100+)
cargo install --path crates/cli-app --locked

# 1. Diagnose local tools, mbx build cache, deslop-please >= 0.3.0, deslopfy >= 0.5.0, tokensave, and anti-slop
unsloppy doctor

# 2. Preview and initialize starter configs & hooks (phase: init)
unsloppy init
unsloppy init --apply

# 3. Run sub-second static + companion checks on every edit/commit (phase: pre-commit)
unsloppy check --changed --strict

# 4. Run full verification gate and record an honest receipt (phase: post-build)
unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json

# 5. Run live planted-defect selftest to prove the harness catches real bugs
unsloppy selftest

# 6. Diff a PR head receipt against a receipt captured on your base branch (phase: pre-pr)
unsloppy inspect --diff base-receipt.json .unsloppy/receipt.json

# 7. Generate shell completions or export the Usage KDL spec
unsloppy completions zsh > ~/.zfunc/_unsloppy
unsloppy usage > completions/unsloppy.usage.kdl
```

## AI Agent Harness & `rmcp` MCP Integration (Antigravity / Claude Code / Codex / Cursor)

Canonical principles, skills, and reviewer agents live in `ai/`. Sync manifests and multi-harness plugin files deterministically, inspect local crate APIs offline, and connect the `rmcp 3.14` stdio MCP server (14 tools + 6 guided prompts; waivers stay human-only in the CLI):

```bash
unsloppy ai sync                                      # generate plugin.json, .claude-plugin/, .cursor-plugin/, .agents/, skills/, agents/
unsloppy ai sync --check                              # verify zero drift in CI
unsloppy ai crate-context --write                     # emit edition, MSRV, dependencies & ecosystem guidance to .unsloppy/crate-context.md
unsloppy ai crate-context --crate serde               # inspect real pub API & features offline from workspace or $CARGO_HOME
unsloppy mcp print --client all                       # print exact stdio MCP config snippets for Claude, Codex, Cursor & Antigravity
unsloppy mcp print --client antigravity --with-tokensave
unsloppy mcp install --provider antigravity --scope project --dry-run
unsloppy mcp install --provider all --dry-run
unsloppy mcp status                                   # inspect registered providers + tokensave status
unsloppy mcp                                          # run the rmcp 3.14 MCP server over stdio JSON-RPC 2.0
```

## Documentation

| Guide | What It Covers |
|---|---|
| [`docs/GETTING_STARTED.md`](docs/GETTING_STARTED.md) | End-to-end onboarding: installation, `mbx`, `deslopfy`, `tokensave`, `anti-slop`, `doctor`/`init`/`check`/`gate`/`inspect`, git hooks, and CI setup. |
| [`docs/INTEGRATIONS.md`](docs/INTEGRATIONS.md) | Deep-dive configuration and diagnostics for `deslop-please` (v0.3.0+), `deslopfy` (v0.5.0+), `mr-boxington` (`mbx`), `tokensave`, `anti-slop`, and `usage-rs`. |
| [`docs/ANTIGRAVITY.md`](docs/ANTIGRAVITY.md) | Dedicated Google Antigravity guide: `.agents/rules/`, `.agents/skills.json`, `.agents/agents.json`, `~/.gemini/config/mcp_config.json`, `agy mcp`, policy allowlists, and pairing with `tokensave`. |
| [`docs/CLI_REFERENCE.md`](docs/CLI_REFERENCE.md) | Complete command-by-command reference generated from `usage-rs` (`completions/unsloppy.usage.kdl` + `man/man1/unsloppy.1`). |
| [`docs/RULES_CATALOG.md`](docs/RULES_CATALOG.md) | Complete D0 static rules catalog (`CORE_*`, `RUST_*`, `GO_*`, `TS_*`, `WIRE_*`), AST/lexical hybrid scanning, `[[custom_rules]]`, and human-only waivers. |
| [`docs/MCP_SERVER.md`](docs/MCP_SERVER.md) | Stdio `rmcp 3.14` MCP server guide: all 14 `unsloppy_*` tools, 6 prompts, `unsloppy mcp install` for Antigravity/Claude/Codex/Cursor, and `tokensave` pairing. |
| [`docs/RECEIPTS_AND_CI.md`](docs/RECEIPTS_AND_CI.md) | Verification receipts, `TAINTED` triggers, `inspect --diff` regression blocking, GitHub Actions & SARIF recipes, and terminal-native styling. |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | Four verification layers, lower-triangular 13-crate DSM (`crate_order`), dependency policy, and foundational invariants. |

## Developing `unsloppy` itself

Run this once after cloning to enforce dogfooded git hooks:

```bash
git config core.hooksPath .githooks
```

- `pre-commit`: runs `unsloppy check --strict` before every commit.
- `pre-push`: runs `unsloppy gate --phase post-build --strict --require-untainted` and refuses to push unless the receipt is `CLEAN (UNTAINTED)`.
