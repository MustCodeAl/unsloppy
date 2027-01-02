# `unsloppy`

[![MCP Badge](https://lobehub.com/badge/mcp/mustcodeal-unsloppy?style=flat)](https://lobehub.com/mcp/mustcodeal-unsloppy)

A lean Rust engineering harness that catches AI-generated code slop, API guideline regressions, architectural drift, security hazards, and dishonest verification across **Rust**, **Go**, **TypeScript**, and cross-language backend/frontend contracts.

## What Makes It Different

1. **Evidence-Based Dependencies & Pure Safe Rust**: Uses audited permissive crates where they deliver correctness or speed wins ([`rmcp`](https://github.com/modelcontextprotocol/rust-sdk) `3.17` with `macros`/`schemars` for the stdio MCP server, [`mcp-dock-lib-rs`](https://crates.io/crates/mcp-dock-lib-rs) `0.5.0` for multi-client MCP registration across 46 AI clients, [`usage-rs`](https://usage.jdx.dev/rust/) `7.7` for declarative CLI parsing, `ValueEnum`, `ArgGroup`, `Config`, dynamic help, shell completions, man pages, and Usage KDL specs, and `anstream` + `anstyle` `1.0` for `NO_COLOR`/`CLICOLOR`/TTY-safe terminal colors). The codebase enforces `#![forbid(unsafe_code)]`, maintains a strict 15-crate lower-triangular DSM, targets your system Rust **1.101+** toolchain (`edition = "2024"`, `style_edition = "2024"`, with no pinned `rust-toolchain.toml` download), uses `mimalloc` + stabilized `std::alloc::Allocator` and thread-local `oxc_allocator` arenas, `globset` glob matching, `aho-corasick` SIMD secret prefiltering, and a content-addressed companion cache for fast scanning, and builds with ThinLTO.
2. **Four Verification Layers**:
   - **`D0` (Pure Static, sub-second, zero compiler or AI)**: 124 native deterministic rules across `CORE_*` (20, including `CORE_HARDCODED_LOCAL_PATH`, `CORE_COMMENT_SLOP`, and 5 Twelve-Factor App rules `CORE_12F_*`), `UI_*` (18, backed by `a11y-static`, `html-conform`, `cssparser`, `csscolorparser`, and `scraper` for native WCAG 2.2 contrast with local CSS cascade, HTML5 schema/CSP conformance, keyboard/focus a11y, missing `img alt`, unlabeled form controls, skipped heading levels, positive `tabindex`, `transition: all`, reduced-motion, glassmorphism, AI gradients, `100vh`, UI copy clichés, and decorative emojis), `RUST_*` (53) (AST-backed soundness, 12 BeautifulRust idioms, error-handling, ownership, async, and API ergonomics checks, including `RUST_DERIVABLE_STRUCT_BOUNDS`, `RUST_CUSTOM_ORD_DERIVED_EQ`, `RUST_PUBLIC_MISSING_DEBUG`, `RUST_ERROR_ENUM_NO_ERROR_IMPL`, `RUST_DOC_EXAMPLE_UNWRAP`, `RUST_PUB_STD_INTO_IMPL`, `RUST_AD_HOC_FROM_STR`, `RUST_DROP_BLOCKING`, `RUST_SENSITIVE_FIELD_DEBUG`, `RUST_ENV_MUTATION_IN_PROD`, `RUST_PUB_REF_OPTION_PARAM`, and `RUST_MISMATCHED_SMART_PTR`), `GO_*` (18, including root & nested monorepo `.go-arch-lint.yml` v3 checks, background UI mutations & render-body signal writes), `TS_*` (11), and `WIRE_*` (4), plus GitHub Actions template-injection/permission/macOS-tarball audits, Rust UTF-8 byte-slice, HTTP client timeout, unbounded `to_bytes` & AST regex guards, TS double-cast & `ts_layer_order` boundaries, `[[custom_rules]]`, scoped `[[exceptions]]`, file-level `// unsloppy:allow-file` waivers, configurable `max_prod_file_lines` / `max_fn_lines` / `max_dir_files` (with per-language `*_by_lang` overrides), and strict `unsloppy.toml` crate-layer boundaries.
   - **`D1` (Compiler & Toolchain)**: Integrates feature-aligned `cargo fmt`/`clippy`/`test`/`nextest`/`doc` (`RUSTDOCFLAGS=-D warnings`)/`cargo-deny`/`cargo-audit`/`cargo-outdated`/`cargo-shear` (`cargo-machete` fallback)/`deslop-please` (v0.3.0+, v0.4.0+ recommended across Rust/Go/TS + multi-language `check`)/`cargo-deslopfy` (v0.5.0+ with `--changed-since` & baseline tracking)/`cargo-semver-checks`, `gofmt`/`go vet`/`mygo vet`/`go test -race`/`golangci-lint`/`deadcode`/`go-arch-lint`/`govulncheck`/`capslock`, `zizmor`, and `tsc`/`oxlint`/`biome`/`eslint`/`knip`.
   - **`D2` (Runtime & Formal)**: Bounded resource limits, race tests, `nilaway` (`PrePr`), target-triggered `rust_kani` (`#[kani::proof]`) and `ts_tla` (`tla-ts` over `*.tla.{ts,tsx,mts,js,mjs}`, `*.tla`+`.cfg`, or workspace-relative `ts_tla_specs` in `unsloppy.toml`, honoring `exclude_dirs` and failing loudly on missing paths), `unsloppy selftest` live planted-defect verification (`138/138`), and **Able-to-fail** (proven to fail loudly on a real broken example before trusting a pass) formal/invariant checks.
   - **`A1` (AI Cognitive & Copy Clarity)**: Concise engineering principles, 3-layer Rust metacognition & review/port playbooks, offline crate-context generation (`unsloppy ai crate-context`), deletion-first audits, blinded evaluation hygiene, multi-harness plugin generation (10 skills + Google Antigravity `.agents/` rules & discovery manifests), and an independent third-party `copy-clarity-reviewer` subagent.
3. **Programmatic Rust Library API (`crates/unsloppy`) & Architecture Diagnostics**:
   - Embed `unsloppy` directly in `xtask` runners, integration tests, and build tooling without spawning CLI subprocesses (see [`docs/library-api.mdx`](docs/library-api.mdx)).
   - Built-in workspace **Dependency Structure Matrix** (`unsloppy dsm`) with `Ca`/`Ce`/instability metrics and DAG enforcement, **`Cargo.lock` dependency audits** (`unsloppy deps` for duplicates, git sources, native TLS, and features), **`cargo build --timings` analysis** (`unsloppy timings`), **offline crate API inspection** (`unsloppy ai crate-context --crate <name>`), and **system-`rustc` diagnostics** (`unsloppy doctor` probing `probe_system_tool`, `mbx`, and `RUSTC_WRAPPER` conflicts).
4. **Optional External Companions (Zero Vendor Lock-in)**:
   `unsloppy`'s 135 native static rules, AST engines, dependency/DSM/timings analyzers, and verification receipts are 100% independent first-party Rust code. When you choose to install external third-party CLIs on your `PATH`, `unsloppy` automatically detects and orchestrates them as optional companions (with a content-addressed embedded Turso SQL store (`$XDG_CACHE_HOME/unsloppy/store/`) cache keyed by parallel `rayon` metadata fingerprints, bypassable via `UNSLOPPY_NO_CACHE=1`, and language-aware `--changed` skipping):
   - **[`deslop-please`](https://github.com/Miki000000/deslop-please) (v0.3.0+, v0.4.0+ recommended, third-party companion)**: Integrated across `unsloppy check` (`--json`, all 9 lints: `module-cycle`, `tangle`, `field-leak`, `shallow-module`, `wide-directory`, `long-file`, and `time-in-test` in v0.3.0+, plus `repeated-work` and `repeated-logic` in v0.4.0+, across all 8 supported languages, `disabled_rules` -> `--ignore`, Rust feature/target flags, `.deslop-please.allow` + `fixed_allowed` hints), `unsloppy gate` (`rust_deslop_please`, `go_deslop_please`, `ts_deslop_please`), `unsloppy doctor` (`>= 0.3.0` minimum, `0.4.0+` recommended), and receipt provenance.
   - **[`deslopfy`](https://github.com/Miki000000/deslopfy) (v0.5.0+, third-party companion)**: Integrated across `unsloppy check` (`--format json`, `--changed-since HEAD` on `--changed`, `deslopfy-baseline.toml` stale-baseline deltas, `disabled_core` reasons), `unsloppy gate` (`rust_deslopfy` with stale-baseline diagnostics & core-warning surfacing), `unsloppy doctor` (`>= 0.5.0` version probe), and receipt provenance.
   - **[`mr-boxington` (`mbx`)](https://mr-boxington.jdx.dev/setup) & [`mise`](https://mise.jdx.dev) (third-party companions)**: Shared Cargo build-cache integration across worktrees, projects, and CI (`mbx doctor` health probe, `RUSTC_WRAPPER` conflict detection, receipt provenance), `mise` layered configuration (`mise.toml` `[settings.unsloppy]` & `[env]`), and first-class `mise` installation (`mise use -g github:MustCodeAl/unsloppy` or `contrib/mise/unsloppy`).
   - **[`tokensave`](https://github.com/tokensave-dev/tokensave-cli) (third-party companion)**: Semantic code-graph MCP & CLI companion. `.tokensave/` is skipped by the D0 scanner, probed in `unsloppy doctor`, shown in `unsloppy mcp status`, and bundled via `unsloppy mcp print --with-tokensave`.
   - **[`anti-slop`](https://github.com/miqdadbadjuber/anti-slop) (v4.1+, third-party companion)**: A1 UI, copywriting, accessibility (40 rules `R-01..R-40` + `contrast-check.py`), mobile-layout, and code-comment slop filter. Ingests `anti-slop/audit-*.md`, checks UI/web projects for `DESIGN.md` (`ANTISLOP_R_37`), and probes plugin version, saved mode, and contrast checker in `unsloppy doctor`.
   - **[`mcp-dock-lib-rs`](https://crates.io/crates/mcp-dock-lib-rs) (`0.5.0`)**: Multi-client MCP registration, drift detection, and snippet generation for the `rmcp 3.17` stdio MCP server (**15 `unsloppy_*` tools + 6 guided prompts**) across **46 verified AI clients** (including Antigravity, Cursor, VS Code, Claude Code, Codex, JetBrains, Zed, Neovim, Raycast, Warp, Crush, oterm, Rovo Dev, Trae/Trae CN, and more).
   - **[`usage-rs`](https://usage.jdx.dev/rust/) `7.7` + `usage-ide-completions` + `usage-mcp-bridge` + `anstream` `1.0`**: Declarative typed CLI parsing with strict unknown-flag rejection, shell/IDE completions and MCP tool/SDK exports (`unsloppy completions <target>`, including `mcp-schema`, `mcp-rmcp`, and `mcp-rust-sdk`), committed Usage KDL spec (`completions/unsloppy.usage.kdl`), man page (`man/man1/unsloppy.1`), generated Markdown CLI reference (`docs/cli-reference.mdx`), and `--color auto|always|never` terminal output.
5. **Honest Verification Receipts, 6-Layer Configuration & 9 Output Formats**:
   - Missing optional tools mark the run `DEGRADED` and mark `.unsloppy/receipt.json` `TAINTED`. Active waivers, scoped `[[exceptions]]`, file-level `// unsloppy:allow-file` comments, expired waivers, `--skip`/`--only`, uncommitted git trees, and unverified `unsafe` blocks also taint the receipt, while static runtime capability surfaces (`exec`, `network`, `ffi_cgo`, `dynamic_eval`) catch unexpected capability creep in `unsloppy inspect --diff`.
   - 6-layer configuration resolves in deterministic precedence (`defaults < global < mise < project < local < env`) and can be inspected at any time via `unsloppy config [--json]`.
   - Supports **9 output formats** (`human`, `agent`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`) plus `summary_only` score mode in MCP, including dedicated `--format agent` (`--agent`) zero-ANSI `UNSLOPPY_REPORT v1` briefs with `@ file:line | snippet`, `WAVES:`, and `NEXT:` commands, deduplicated box-framed `--verbose` terminal rule cards (100% `anstream`/`anstyle`), **13 `--group-by` dimensions**, multi-facet triage filters, JSON `fields`/`sections` token shaping, a 10-cell visual score meter (`[████████░░]`), and a Gate Summary line (`passed · degraded · failed · total ms`).

## Install, Upgrade & Uninstall

`unsloppy` builds and runs against your **system-installed `rustc`** (Rust `1.101+`, no `rust-toolchain.toml` forced toolchain download), and `unsloppy doctor` probes system-installed Rust tools cleanly via `probe_system_tool` without being hijacked by repo-local toolchain overrides.

```bash
# Option 1: Install prebuilt release binary via mise (recommended)
mise use -g github:MustCodeAl/unsloppy
# Or link the bundled mise plugin directly:
mise plugins link unsloppy ./contrib/mise/unsloppy && mise use -g unsloppy@0.10.0

# Option 2: One-line installer (prefers mise, then verified GitHub release tarball, then system Cargo)
curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh

# Option 3: Install from Git with your system Cargo/rustc (Rust 1.101+)
cargo install --git https://github.com/MustCodeAl/unsloppy.git --tag v0.10.0 --locked unsloppy-cli

# Option 4: Install from a local checkout
cargo install --path crates/cli --locked
```

Built-in lifecycle management commands:

```bash
unsloppy install --all --dry-run            # preview binary + hooks + MCP setup
unsloppy install --all                      # install binary, agent/git hooks, and MCP registrations
unsloppy upgrade --check                    # check if a newer GitHub release is available (alias: update)
unsloppy upgrade                            # upgrade via auto-detected method (mise, cargo, or archive)
unsloppy uninstall --dry-run                # preview removal
unsloppy uninstall --all                    # remove binary and user-scope MCP registrations
```

## Quickstart

```bash
# 1. Diagnose system tools, mbx build cache, deslop-please >= 0.3.0 (0.4.0+ recommended), deslopfy >= 0.5.0, tokensave, and anti-slop
unsloppy doctor

# 2. Inspect active layered configuration sources (global, mise, project, local, UNSLOPPY_* env)
unsloppy config

# 3. Preview and initialize starter configs & hooks (phase: init)
unsloppy init
unsloppy init --apply

# 4. Run sub-second static + companion checks on every edit/commit (add --agent for AI coding agents)
unsloppy check --changed --strict
unsloppy check --changed --strict --agent --verbose

# 5. Run full verification gate and record an honest receipt (phase: post-build)
unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json

# 6. Run live planted-defect selftest (125/125) to prove the harness catches real bugs
unsloppy selftest

# 7. Diff a PR head receipt against a receipt captured on your base branch (phase: pre-pr)
unsloppy inspect --diff base-receipt.json .unsloppy/receipt.json

# 8. Generate wave-ordered batch-fix scripts (dry-run unified diff by default; `--apply` writes atomically)
unsloppy plan --script python -o unsloppy_batch_fix.py
unsloppy plan --script node --script-scope mechanical-only -o unsloppy_batch_fix.mjs
unsloppy plan --script prompt -o unsloppy_swarm_prompt.md

# 9. Generate shell completions or export the Usage KDL spec
unsloppy completions zsh > ~/.zfunc/_unsloppy
unsloppy spec > completions/unsloppy.usage.kdl
```

## Programmatic Rust Library API

Add `unsloppy` to your `Cargo.toml` to invoke checks, gates, DSM layering, dependency audits, and harness sync directly in Rust:

```toml
[dependencies]
unsloppy = { git = "https://github.com/MustCodeAl/unsloppy.git", tag = "v0.10.0" }
```

```rust
use unsloppy::{BatchScriptFormat, BatchScriptOptions, CheckRequest, GateRequest, Unsloppy};

let client = Unsloppy::new(".");
let check = client.check(CheckRequest::changed().strict())?;
if !check.is_clean() {
    eprintln!("{}", check.render_human());
    let script = check.generate_batch_script(&BatchScriptOptions::new(BatchScriptFormat::Python));
    println!("Generated {} ({} groups)", script.filename, script.included_groups);
}
let _gate = client.gate(GateRequest::post_build())?;
```

See [`docs/library-api.mdx`](docs/library-api.mdx) for all methods on `Unsloppy`, `CheckRequest`, `CheckOutcome`, `BatchScriptOptions`, `GateRequest`, `UnsloppyError`, and re-exported types.

## AI Agent Harness & `rmcp` MCP Integration (46 AI Clients via `mcp-dock-lib-rs` `0.5.0`)

Canonical principles, skills, and reviewer agents live in `ai/`. Sync multi-harness plugin files deterministically, inspect local crate APIs offline, and connect the `rmcp 3.17` stdio MCP server (16 tools + 6 guided prompts; waivers stay human-only in the CLI) across 46 supported AI clients via `mcp-dock-lib-rs` `0.5.0`:

```bash
unsloppy ai sync                                      # generate plugin.json, .claude-plugin/, .codex-plugin/, .cursor-plugin/, .agents/, skills/, agents/
unsloppy ai sync --check                              # verify zero drift in CI
unsloppy ai crate-context --write                     # emit edition, MSRV, dependencies & ecosystem guidance to .unsloppy/crate-context.md
unsloppy ai crate-context --crate serde               # inspect real pub API & features offline from workspace or $CARGO_HOME
unsloppy mcp print --client all                       # print ready-to-paste stdio MCP snippets (Antigravity, Claude, Codex, Cursor, JetBrains, Neovim, Raycast, VS Code, Windsurf, Zed)
unsloppy mcp print --client antigravity --with-tokensave
unsloppy mcp install --provider antigravity --scope project --dry-run
unsloppy mcp install --provider all --dry-run         # auto-detect and preview registration across all 46 supported AI clients
unsloppy mcp status                                   # inspect registered/drifted clients + tokensave status
unsloppy mcp                                          # run the rmcp 3.17 MCP server over stdio JSON-RPC 2.0
```

## Documentation

| Guide | What It Covers |
|---|---|
| [`docs/getting-started.mdx`](docs/getting-started.mdx) | End-to-end onboarding: install, system `rustc` doctor, layered config (`unsloppy config`), companions, `init`/`check`/`gate`/`inspect`, git hooks, and CI setup. |
| [`docs/install-and-lifecycle.mdx`](docs/install-and-lifecycle.mdx) | Installation methods (`mise`, `install.sh`, Cargo, prebuilt archives), `unsloppy install`/`upgrade`/`uninstall`, system `rustc` probing, and `unsloppy doctor`. |
| [`docs/configuration.mdx`](docs/configuration.mdx) | Complete 6-layer config schema & precedence (`defaults < global < mise < project < local < env`), all `unsloppy.toml` keys, `UNSLOPPY_*` env vars, and `unsloppy config`. |
| [`docs/output-and-filtering.mdx`](docs/output-and-filtering.mdx) | All 9 output formats (`human`, `agent`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`, plus `summary_only`), deduplicated `--verbose` cards, 13 `--group-by` dimensions, triage filters, and JSON token shaping. |
| [`docs/receipts-and-gates.mdx`](docs/receipts-and-gates.mdx) | Verification phases (`pre-commit`, `post-build`, `pre-pr`), `DEGRADED`/`TAINTED` semantics, `--with` deep Rust tools, capability surfaces, and `inspect --diff` regression blocking. |
| [`docs/rules-catalog.mdx`](docs/rules-catalog.mdx) | Exhaustive reference for all 122 native `D0` rules (`CORE_*`, `UI_*`, `RUST_*`, `GO_*`, `TS_*`, `WIRE_*`), AST/lexical fallback, ingested companion rules, `[[custom_rules]]`, scoped `[[exceptions]]`, `// unsloppy:allow-file`, and human-only waivers. |
| [`docs/library-api.mdx`](docs/library-api.mdx) | Programmatic Rust library API (`crates/unsloppy`): `Unsloppy`, `CheckRequest`, `CheckOutcome`, `GateRequest`, `UnsloppyError`, DSM/deps/timings/crate-context, and re-exported types. |
| [`docs/mcp-server.mdx`](docs/mcp-server.mdx) | Stdio `rmcp 3.17` MCP server reference: all 15 `unsloppy_*` tools (schemas & annotations), 6 guided prompts, waiver blocking, 46 AI clients via `mcp-dock-lib-rs`, and `tokensave` pairing. |
| [`docs/cli-reference.mdx`](docs/cli-reference.mdx) | Complete command-by-command reference auto-generated from `usage-rs` (`completions/unsloppy.usage.kdl` + `man/man1/unsloppy.1`). |
| [`docs/integrations.mdx`](docs/integrations.mdx) | Deep-dive configuration and diagnostics for `deslop-please` (v0.3.0+, v0.4.0+ recommended), `deslopfy` (v0.5.0+), `mr-boxington` (`mbx`) & `mise`, `tokensave`, `anti-slop`, `mcp-dock-lib-rs` (`0.5.0`), and `usage-rs` (`7.7`). |
| [`docs/antigravity.mdx`](docs/antigravity.mdx) | Dedicated Google Antigravity guide: `.agents/rules/`, `.agents/skills.json`, `.agents/agents.json`, `~/.gemini/config/mcp_config.json`, `agy plugin`, policy allowlists, and pairing with `tokensave`. |
| [`docs/receipts-and-ci.mdx`](docs/receipts-and-ci.mdx) | Verification receipts, `TAINTED` triggers, `inspect --diff` regression blocking, GitHub Actions & SARIF recipes, score meter, Gate Summary, and terminal-native styling. |
| [`docs/architecture.mdx`](docs/architecture.mdx) | Four verification layers, lower-triangular 15-crate DSM (`crate_order`), programmatic library crate, dependency policy, and foundational invariants. |

## Developing `unsloppy` Itself

Run this once after cloning to enable the repository git hooks:

```bash
git config core.hooksPath .githooks
```

Use `mise run pre-commit` for fast local checks (format, clippy, harness sync, and doc-count parity) and `mise run ci` for the full verification suite.

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
