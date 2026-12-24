# Getting Started with `unsloppy`

This guide takes you from zero to full verification in five minutes across **Rust**, **Go**, **TypeScript/Next.js**, and **polyglot full-stack** repositories—including installation, layered configuration, real terminal output walkthroughs, AI/git hooks, and troubleshooting.

---

## 1. Prerequisites, Installation, Upgrade & Uninstall

`unsloppy` targets **Rust 1.100 or newer** (`edition = "2024"`, `rustfmt.toml` `style_edition = "2024"`, stabilized `std::alloc::Allocator`, and `usage-rs` `7.6`). It uses your **system-installed Rust toolchain** directly (no `rust-toolchain.toml` forced download), and `unsloppy doctor` probes system tools via `probe_system_tool` (stripping `RUSTUP_TOOLCHAIN` and `MISE_RUST_VERSION`).

### Install the CLI

```bash
# Option 1: Prebuilt release binary via mise (recommended)
mise use -g github:MustCodeAl/unsloppy

# Option 2: Shell installer (uses mise if present, else verifies SHA256 release tarball, else builds via system cargo)
curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh

# Option 3: Install from Git with system Cargo/rustc (Rust 1.100+)
cargo install --git https://github.com/MustCodeAl/unsloppy.git --tag v0.6.0 --locked cli-app

# Option 4: Install from a local checkout
cargo install --path crates/cli-app --locked

# Verify installation and prove every built-in rule catches planted defects
unsloppy --version
unsloppy selftest
```

`scripts/install.sh` honors `UNSLOPPY_METHOD` (`auto`, `mise`), `UNSLOPPY_VERSION` (`latest` or a tag such as `v0.6.0`), and `UNSLOPPY_INSTALL_DIR` (default `~/.local/bin`). See [`docs/INSTALL_AND_LIFECYCLE.md`](INSTALL_AND_LIFECYCLE.md) for all lifecycle flags.

### One-Command Setup, Upgrades & Removal

```bash
# Preview or run full setup (binary + detected AI/git hooks + user-scope MCP registration)
unsloppy install --all --dry-run
unsloppy install --all

# Check for a newer GitHub release or upgrade via auto-detected method (mise, cargo, or archive)
unsloppy upgrade --check            # alias: unsloppy update --check
unsloppy upgrade                    # add --version v0.6.0 or --method cargo to override

# Preview or remove the binary (and optionally user-scope MCP registrations)
unsloppy uninstall --dry-run
unsloppy uninstall --all
```

### Shell Completions, Man Page & Library API

`unsloppy` is compiled with `usage-rs` `7.6` and ships `completions/unsloppy.usage.kdl` and `man/man1/unsloppy.1` alongside runtime completion generation (`bash`, `zsh`, `fish`, `powershell`/`pwsh`, `elvish`):

```bash
mkdir -p ~/.zfunc
unsloppy completions zsh > ~/.zfunc/_unsloppy
unsloppy completions bash > ~/.local/share/bash-completion/completions/unsloppy
unsloppy completions fish > ~/.config/fish/completions/unsloppy.fish
man ./man/man1/unsloppy.1
```

To embed `unsloppy` directly inside Rust `xtask` runners or integration tests without spawning a subprocess, see [`docs/LIBRARY_API.md`](LIBRARY_API.md).

---

## 2. Layered Configuration (`unsloppy config`)

`unsloppy` merges settings from six layers in strict lowest-to-highest precedence (with `#[serde(deny_unknown_fields)]` rejecting typos immediately):

1. **Built-in defaults** (`max_prod_file_lines = 800`, auto-detected language packs).
2. **User global config**: `$XDG_CONFIG_HOME/unsloppy/config.toml` or `~/.config/unsloppy/config.toml` (also accepts `unsloppy/unsloppy.toml`).
3. **Project `mise` files**: `mise.toml`, `.mise.toml`, `mise.local.toml` (`[settings.unsloppy]` or `[unsloppy]`, plus `[env]` `UNSLOPPY_*` / legacy `DESLOP_*`).
4. **Project config**: `$UNSLOPPY_CONFIG`, or the first existing file among `unsloppy.toml`, `.unsloppy/config.toml`, `.unsloppy.toml`, and legacy `deslop.toml`.
5. **Project local override**: `unsloppy.local.toml` and `.unsloppy/config.local.toml` (gitignored developer overrides).
6. **Process environment variables**: `UNSLOPPY_*` (with `DESLOP_*` fallback), including `UNSLOPPY_CONFIG`, `UNSLOPPY_LANGUAGES`, `UNSLOPPY_MAX_PROD_FILE_LINES`, `UNSLOPPY_EXCLUDE_DIRS`, `UNSLOPPY_DISABLED_RULES`, `UNSLOPPY_RUST_ALL_FEATURES`, `UNSLOPPY_RUST_FEATURES`, `UNSLOPPY_RUST_TARGET`, `UNSLOPPY_RUST_DEEP_CHECKS`, `UNSLOPPY_RUST_MIN_COVERAGE_LINES`, `UNSLOPPY_GATE_TIMEOUT_SECS`, and `UNSLOPPY_COLOR`.

Inspect active sources and resolved values in any directory:

```bash
unsloppy config
unsloppy config --json
```

See [`docs/CONFIGURATION.md`](CONFIGURATION.md) for all 18 TOML keys and `[[custom_rules]]` syntax.

---

## 3. Recommended Companion Toolchain

Install the core companion tools orchestrated inside `unsloppy check`, `unsloppy gate`, and AI coding sessions:

```bash
# 1. Multi-language structural architecture linter (runs in check + D1 gate across 8 languages)
cargo install deslop-please --locked

# 2. Deterministic AI-slop Rust linter (runs in check + D1 as `rust_deslopfy`)
cargo install deslopfy --locked

# 3. Shared Rust build cache across worktrees via mr-boxington (mbx)
cargo install mbx --locked && mbx setup && mbx doctor

# 4. Local semantic code-graph CLI & MCP server for AI agents
cargo install tokensave

# 5. AI UI, copy, accessibility & comment slop filter (pairs with DESIGN.md)
npx antislop-ai

# 6. Core Rust D1 audit tools
cargo install cargo-deny cargo-shear cargo-nextest --locked
```

See [`docs/INTEGRATIONS.md`](INTEGRATIONS.md) for setup, doctor probes, and deep Rust ecosystem tools (`cargo-audit`, `cargo-vet`, `cargo-geiger`, `cargo-kani`, `cargo-mutants`, `cargo-llvm-cov`, `cargo-careful`, `cargo-hakari`, `cargo-anneal`, `zizmor`, `rust-anything`, `fast-anything`).

---

## 4. 5-Minute Quickstarts by Stack

### 4.1 Rust Crate or Workspace

```bash
cd my-rust-workspace

# 1. Diagnose system Rust toolchain, mbx, RUSTC_WRAPPER conflicts, deslop-please, and deslopfy
unsloppy doctor

# 2. Preview and apply starter clippy.toml, deny.toml, unsloppy.toml, .unsloppy/rust-lints.toml, and hooks
unsloppy init
unsloppy init --apply

# 3. Generate offline crate-context for you and AI agents (.unsloppy/crate-context.md)
unsloppy ai crate-context --write

# 4. Run sub-second D0 + AST + companion checks on uncommitted edits
unsloppy check --changed --strict

# 5. Audit 14x14 / workspace crate layering (DSM) and Cargo.lock duplicates
unsloppy dsm
unsloppy deps

# 6. Run full D0 + D1 build gate and write an atomic verification receipt
unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json
```

Tip: For multi-crate workspaces, declare `layer_order` and `crate_order` in `unsloppy.toml` so `unsloppy dsm` and `CORE_BOUNDARY_DAG` enforce strict lower-triangular layering on every commit.

### 4.2 Go Service or Monorepo

```bash
cd my-go-service

# 1. Diagnose Go, gofmt, golangci-lint, go-arch-lint, govulncheck, deadcode, staticcheck, and deslop-please
unsloppy doctor

# 2. Preview and write starter .golangci.yml, .go-arch-lint.yml (v3), and unsloppy.toml
unsloppy init
unsloppy init --apply

# 3. Run fast Go D0 + tree-sitter-go AST + .go-arch-lint.yml boundary checks
unsloppy check --lang go --strict

# 4. Run Go D1 build gate (gofmt, go vet, go test -race -shuffle=on -count=1, golangci-lint, deadcode, go-arch-lint, govulncheck)
unsloppy gate --phase post-build --lang go --receipt .unsloppy/receipt.json
```

For nested Go monorepos, `pack-go` discovers every `go.mod` root automatically and qualifies step names as `go_test_race(services/auth)`.

### 4.3 TypeScript / Next.js Frontend

```bash
cd my-nextjs-app

# 1. Diagnose node/bun, tsc, oxlint/biome/eslint, knip, deslop-please, and anti-slop
unsloppy doctor

# 2. Preview and write starter unsloppy.toml
unsloppy init --apply
```

Add `ts_layer_order` to `unsloppy.toml` to prevent UI components from importing server/infra internals or skipping layers, and create `DESIGN.md` at the repo root so `anti-slop` rule `R-37` (`ANTISLOP_R_37`) has a visual direction contract:

```toml
languages = ["typescript"]
max_prod_file_lines = 450
ts_layer_order = ["domain", "services", "components", "app"]
exclude_dirs = [".next", "dist", "coverage"]
```

```bash
# Run oxc_parser AST + ts_layer_order + deslop-please + anti-slop audit checks
unsloppy check --lang ts --strict

# Run D1 typecheck, linter (oxlint/biome/eslint), knip, and deslop-please
unsloppy gate --phase post-build --lang ts --receipt .unsloppy/receipt.json
```

### 4.4 Polyglot Full-Stack Repo with Wire Contracts

When a repository pairs a Rust (`Cargo.toml`) or Go (`go.mod`) backend with a TypeScript (`package.json` / `tsconfig.json`) frontend, `WirePack` activates automatically (or via `wire_dto_types` / `wire_client_dirs` in `unsloppy.toml`):

```toml
languages = ["rust", "typescript", "wire"]
max_prod_file_lines = 500
ts_layer_order = ["types", "api", "hooks", "ui"]
wire_dto_types = ["SessionEvent", "UserProfileDto", "JobStatus"]
wire_client_dirs = ["web/src/api"]
```

```bash
# Check backend, frontend, and cross-language wire contracts together
unsloppy check --strict

# Run full pre-pr gate across all detected packs (including zizmor for .github/workflows)
unsloppy gate --phase pre-pr --strict --require-untainted --receipt .unsloppy/receipt.json
```

---

## 5. Understanding `unsloppy` Output

### 5.1 `unsloppy check` Output (Inline Snippets, Batch-Fix Plan & 10-Cell Meter)

When `unsloppy check` finds issues, it prints a legend, deduplicated `why:` / `fix:` blocks per rule, inline `▸` code snippets for every blocking `ERROR`, a hotspot-ranked **Batch-Fix Plan** (splitting `Wave A · Blockers (P0/P1)` from `Wave B · Cleanup & Style (P2/P3)`), and a 10-cell score meter bar:

```text
Legend: ERROR=blocking · WARN=review · P0-P3=priority (0=highest)

ERROR P0 RUST_PROD_UNWRAP (2 · trivial)
  why: Calling `.unwrap()` or `.expect()` in production code crashes the entire process on None/Err.
  fix: Return a typed `Result` and propagate with `?`, or handle `None` explicitly.

  - crates/api/src/session.rs:42 — Production `.unwrap()` call on Option/Result.
        42 │ ▸ let token = headers.get("authorization").unwrap();
  - crates/worker/src/queue.rs:88 — Production `.unwrap()` call on Option/Result.
        88 │ ▸ let job = payload.parse::<Job>().unwrap();

WARN P2 RUST_CLONE_DENSITY (2 · moderate)
  why: Excessive `.clone()` calls in production loops add avoidable heap allocations.
  fix: Borrow `&str` / `&[T]` or share immutable data via `Arc` instead of cloning.

  - crates/api/src/session.rs:57 — High `.clone()` density in function `build_session`.
  - crates/api/src/session.rs:63 — High `.clone()` density in function `build_session`.

▸ Batch-Fix Plan (2 wave(s) · up to 2 parallel worker(s))

  Wave A · Blockers (P0/P1)
  1. [P0 · mechanical-replace · parallel-safe] RUST_PROD_UNWRAP ×2 (2 files)
     plan : Replace `.unwrap()` with `?` or `ok_or_else(...)` bottom-up per file; shard disjoint files in parallel.
     start: crates/api/src/session.rs, crates/worker/src/queue.rs

  Wave B · Cleanup & Style (P2/P3)
  2. [P2 · targeted-refactor · parallel-safe] RUST_CLONE_DENSITY ×2 (1 file)
     plan : Borrow `&str` / `&[T]` or share immutable data via `Arc` instead of cloning (edit bottom-up per file).
     start: crates/api/src/session.rs (×2)

  Hotspots: crates/api/src/session.rs (3 hits, 2 rules)
  Verify  : unsloppy check --changed --strict

FAIL  2 errors, 2 warnings · 42 files · 118 ms · score 80/100 [████████░░]
```

Pass `-v` / `--verbose` for line-gutter code previews (`±2` lines) and full metadata, or `-q` / `--quiet` for compact 1-line-per-rule summaries. See [`docs/OUTPUT_AND_FILTERING.md`](OUTPUT_AND_FILTERING.md) for all 8 formats (`human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`), 13 `--group-by` dimensions, and `--fields` / `--sections` projection.

### 5.2 `unsloppy gate` Output (Badges, Gate Summary & Receipt Verdict)

```text
=== Verification Gate ===
  [PASS    ] static_audit         (94 ms)    42 files scanned, 0 errors, 0 warnings (score 100/100)
  [PASS    ] rust_fmt             (312 ms)   All Rust files are properly formatted
  [PASS    ] rust_clippy          (1180 ms)  Clippy passed with zero warnings (via mbx cache)
  [PASS    ] rust_test            (1420 ms)  Workspace unit, integration, and doc tests passed cleanly (via mbx cache)
  [PASS    ] rust_doc             (610 ms)   Rustdoc built cleanly with zero broken links or doc warnings (via mbx cache)
  [PASS    ] rust_deny            (290 ms)   cargo-deny license, advisory, and ban checks passed
  [PASS    ] rust_machete         (110 ms)   Zero unused dependencies found
  [PASS    ] rust_deslop_please   (104 ms)   No module cycles, tangles, field leaks, shallow modules, wide dirs, long files, or time-in-test issues
  [PASS    ] rust_deslopfy        (90 ms)    deslopfy passed with zero findings

  Gate Summary : 9 passed · 0 degraded · 0 failed · 4210 ms total

Receipt Verdict: CLEAN (UNTAINTED — all checks ran honestly on clean committed code)
  Generated At : 2026-12-24T01:55:00Z
  Git Commit   : a1b2c3d4e5f6...
  Audit Score  : 100/100 [██████████] (42 files, 0 errors, 0 warnings, 0 waived)
  Tests        : 128 passed, 0 ignored
```

If any optional tool is missing (`[DEGRADED]`), any step is skipped (`--skip` / `--only`), any waiver is active, or uncommitted edits exist, the receipt prints `Receipt Verdict: TAINTED (...)` with exact bulleted `Why Tainted` explanations.

---

## 6. Wire Git, AI Client Hooks & MCP Servers

```bash
# Install verification hooks for Claude Code, Codex, Cursor, Antigravity, and Git
unsloppy ai hooks --provider all --dry-run
unsloppy ai hooks --provider all

# Sync canonical ai/ rules, 10 skills, and 2 agents across all harnesses
unsloppy ai sync

# Register unsloppy MCP server across detected clients (46 clients via mcp-dock-lib-rs)
unsloppy mcp install --provider all --dry-run
unsloppy mcp install --provider antigravity --scope project
unsloppy mcp status
```

See [`docs/MCP_SERVER.md`](MCP_SERVER.md) and [`docs/ANTIGRAVITY.md`](ANTIGRAVITY.md) for full MCP and IDE integration details.

---

## 7. Troubleshooting FAQ

### Q1. Why did `unsloppy check` report `DESLOP_PLEASE_FIXED_ALLOWED` or `stale_baseline`?
- **`.deslop-please.allow` (`DESLOP_PLEASE_FIXED_ALLOWED`)**: You fixed issues that were previously allowlisted in `.deslop-please.allow`. Refresh the allowlist with `deslop-please --update-allow .deslop-please.allow`.
- **`deslopfy-baseline.toml` (`stale_baseline`)**: Findings dropped below the snapshot in `deslopfy-baseline.toml`. Tighten it with `cargo deslopfy baseline`.
- **`.unsloppy/baseline.json` (`CORE_STALE_WAIVER` / ratchet failure)**: A file referenced in the ratchet was deleted or moved, or a count dropped to zero—run `unsloppy ratchet --tighten` (or clean up `.unsloppy/waivers.json`). Note: `core-ratchet` intentionally refuses to lower a baseline count from `>= 3` to `0` if the rule's tool was skipped or degraded!

### Q2. `unsloppy doctor` shows `[DEGRADED]` for optional tools—will builds fail?
- Without `--strict` or `--require-untainted`, missing optional tools mark those gate steps `DEGRADED` and mark `.unsloppy/receipt.json` `tainted: true`, but `unsloppy gate` still exits `0` if no `Fail` steps occurred.
- With `--strict`, **any** `DEGRADED` step or warning exits `2`. Install the missing tool using the exact command printed in `unsloppy doctor`'s `Action` column (or in CI, ensure every `D1` tool you want enforced is installed).

### Q3. `unsloppy doctor` warns about `RUSTC_WRAPPER` conflict with `mbx` or shared `CARGO_TARGET_DIR`
- **Conflict**: If both `mbx` (`mr-boxington`) and another wrapper (`sccache` in `RUSTC_WRAPPER` or `.cargo/config.toml`) are active, `pack-rust` flags `rustc_wrapper` as `DEGRADED` or `Blocking` (if the wrapper binary is missing). Unset `RUSTC_WRAPPER` / remove `[build] rustc-wrapper` from Cargo config so `mbx` manages caching cleanly, or set `UNSLOPPY_DISABLE_MBX=1` to force plain `cargo`.
- **Worktree contention**: Sharing one `CARGO_TARGET_DIR` across multiple `git worktree` checkouts triggers Cargo target lock contention. Unset `CARGO_TARGET_DIR` and use `mbx setup`.

### Q4. Why did `unsloppy check` or `unsloppy gate` exit with code `2` instead of `1`?
`unsloppy` separates operational errors from policy/verification failures:
- **Exit `0`**: Passed cleanly (or degraded/warned only when `--strict` and `--require-untainted` are off).
- **Exit `1`**: Invalid CLI flags (`usage-rs` unknown flag), malformed TOML config, or I/O error reading/writing files.
- **Exit `2`**: Verification failure (`errors > 0`, `Status::Fail`, `--strict` with warnings or `Status::Degraded`, `--require-untainted` / `--fail-on-taint` on a tainted receipt, or `inspect --diff` regression).

### Q5. `unsloppy mcp status` says `drifted` after upgrading `unsloppy`
If a client config points to an older binary path (for example `~/.cargo/bin/unsloppy` vs. a `mise` shim), re-run:

```bash
unsloppy mcp install --provider all --scope user
unsloppy mcp status
```
