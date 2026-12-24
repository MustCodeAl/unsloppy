# Getting Started with `unsloppy`

This guide covers installing, upgrading, and uninstalling `unsloppy`, inspecting layered configuration, configuring recommended companion tools (`deslop-please`, `deslopfy`, `mr-boxington`, `tokensave`, and `anti-slop`), onboarding a repository, wiring local git hooks and AI clients, and embedding the Rust library API.

## 1. Prerequisites, Installation, Upgrade & Uninstall

`unsloppy` targets **Rust 1.100 or newer** (`edition = "2024"`, `rustfmt.toml` `style_edition = "2024"`, stabilized `std::alloc::Allocator`, and `usage-rs` `7.6`). It uses your **system-installed Rust toolchain** directly (no `rust-toolchain.toml` forced download), and `unsloppy doctor` probes system-installed Rust tools via `probe_system_tool` (stripping `RUSTUP_TOOLCHAIN` and `MISE_RUST_VERSION` and probing outside repo-local `rust-toolchain.toml` files).

### Install the CLI

Pick whichever route fits your environment:

```bash
# Option 1: Prebuilt release binary via mise (recommended)
mise use -g github:MustCodeAl/unsloppy

# Option 2: Shell installer (uses mise if present, else verifies SHA256 release tarball, else builds via system cargo)
curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh

# Option 3: Install from Git with system Cargo/rustc (Rust 1.100+)
cargo install --git https://github.com/MustCodeAl/unsloppy.git --tag v0.6.0 --locked cli-app

# Option 4: Install from a local checkout
cargo install --path crates/cli-app --locked

# Verify installation
unsloppy --version
```

`scripts/install.sh` honors `UNSLOPPY_METHOD` (`auto`, `mise`), `UNSLOPPY_VERSION` (`latest` or a tag such as `v0.6.0`), and `UNSLOPPY_INSTALL_DIR` (default `~/.local/bin`).

### One-Command Setup, Upgrades & Removal

Once installed, `unsloppy` manages its own binary lifecycle, hooks, and MCP registrations:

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

### Shell Completions & Man Page

`unsloppy` is compiled with `usage-rs` `7.6` and ships committed `completions/unsloppy.usage.kdl` and `man/man1/unsloppy.1` alongside runtime completion generation (`bash`, `zsh`, `fish`, `powershell`/`pwsh`, `elvish`):

```bash
# Zsh
mkdir -p ~/.zfunc
unsloppy completions zsh > ~/.zfunc/_unsloppy

# Bash
unsloppy completions bash > ~/.local/share/bash-completion/completions/unsloppy

# Fish
unsloppy completions fish > ~/.config/fish/completions/unsloppy.fish

# View the shipped man page from a checkout
man ./man/man1/unsloppy.1
```

### Using `unsloppy` as a Rust Library

To run static checks, verification gates, DSM layering, or dependency audits directly in Rust (`xtask`, integration tests, or custom tooling) without spawning a subprocess, see [`docs/LIBRARY_API.md`](LIBRARY_API.md).

## 2. Layered Configuration (`unsloppy config`)

`unsloppy` merges settings from six layers in strict lowest-to-highest precedence:

1. **Built-in defaults** (`max_prod_file_lines = 500`, auto-detected language packs).
2. **User global config**: `$XDG_CONFIG_HOME/unsloppy/config.toml` or `~/.config/unsloppy/config.toml` (also accepts `unsloppy/unsloppy.toml`).
3. **Project `mise` files**: `mise.toml`, `.mise.toml`, `mise.local.toml` (`[settings.unsloppy]` or `[unsloppy]` tables, plus `[env]` `UNSLOPPY_*` / legacy `DESLOP_*` keys).
4. **Project config**: `$UNSLOPPY_CONFIG`, or the first existing file among `unsloppy.toml`, `.unsloppy/config.toml`, `.unsloppy.toml`, and legacy `deslop.toml`.
5. **Project local override**: `unsloppy.local.toml` and `.unsloppy/config.local.toml` (for uncommitted developer overrides).
6. **Process environment variables**: `UNSLOPPY_*` (with legacy `DESLOP_*` fallback), including `UNSLOPPY_CONFIG`, `UNSLOPPY_LANGUAGES`, `UNSLOPPY_MAX_PROD_FILE_LINES`, `UNSLOPPY_EXCLUDE_DIRS`, `UNSLOPPY_DISABLED_RULES`, `UNSLOPPY_RUST_ALL_FEATURES`, `UNSLOPPY_RUST_NO_DEFAULT_FEATURES`, `UNSLOPPY_RUST_FEATURES`, `UNSLOPPY_RUST_TARGET`, `UNSLOPPY_RUST_DEEP_CHECKS`, `UNSLOPPY_RUST_MIN_COVERAGE_LINES`, `UNSLOPPY_GATE_TIMEOUT_SECS`, and `UNSLOPPY_COLOR`.

Inspect the exact active sources and resolved values in any directory:

```bash
unsloppy config
unsloppy config --json
```

## 3. Recommended Companion Toolchain

Install the companion tools orchestrated inside `unsloppy check`, `unsloppy gate`, and AI agent workflows:

```bash
# 1. Multi-language structural architecture linter (runs in check + D1 gate)
cargo install deslop-please --locked

# 2. Deterministic AI-slop Rust linter (runs in check + D1 as `rust_deslopfy`)
cargo install deslopfy --locked

# 3. Shared Rust build cache via mr-boxington (mbx)
cargo install mbx --locked && mbx setup && mbx doctor

# 4. Local semantic code-graph CLI & MCP server for AI agents
cargo install tokensave

# 5. AI UI, copy, accessibility & comment slop filter (pairs with DESIGN.md)
npx antislop-ai

# 6. Core Rust D1 audit tools
cargo install cargo-deny cargo-shear cargo-nextest --locked
```

See [`docs/INTEGRATIONS.md`](INTEGRATIONS.md) for detailed configuration options and troubleshooting.

## 4. Onboard a Repository

Run these commands from the root of your target repository:

```bash
# Step 1: Check system toolchains, mbx build cache, deslop-please, deslopfy, tokensave, and anti-slop
unsloppy doctor

# Step 2: Preview starter files before modifying disk
unsloppy init

# Step 3: Write starter guardrails, clippy.toml, deny.toml, unsloppy.toml, and hooks
unsloppy init --apply
```

`unsloppy init --apply` only writes missing files and uses atomic writes so existing configs are never clobbered.

## 5. Daily Verification Workflow

### Fast Pre-Commit Static Audit (`D0`)

Runs in under 500ms without invoking the compiler or any LLM, displaying a 10-cell score meter (`[████████░░]`) and inline code snippets on blocking errors (pass `-v` / `--verbose` for full line-gutter previews and `Why`/`Fix`/`Meta` metadata):

```bash
# Scan only files changed or untracked in git
unsloppy check --changed --strict

# Scan the entire workspace
unsloppy check --strict
```

### Full Post-Build Gate & Honest Receipt (`D0` + `D1`)

Runs static checks plus formatter, Clippy, tests, docs, `cargo-deny`, `cargo-shear`, `deslop-please`, `cargo-deslopfy`, and language-pack linters, printing a Gate Summary (`passed · degraded · failed · total ms`) and writing an auditable receipt:

```bash
unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json
```

If any optional tool is missing, any step is skipped (`--skip` or `--only`), any waiver is active, or the git working tree has uncommitted edits, the receipt is marked `TAINTED` so shortcuts cannot masquerade as a clean pass.

### Pre-PR Regression Diff (`pre-pr`)

Capture a receipt on your base branch (`main`), then compare your feature branch receipt before opening or merging a PR:

```bash
# On base branch
unsloppy gate --phase post-build --receipt base-receipt.json

# On feature branch
unsloppy gate --phase pre-pr --receipt head-receipt.json
unsloppy inspect --diff base-receipt.json head-receipt.json
```

`unsloppy inspect --diff` exits `2` if head turns tainted, drops passing test counts, adds `#[ignore]` tests, increases waivers/suppressions, introduces new `unsafe`/FFI/asm or capability surfaces, or adds static findings.

## 6. Wire Git & AI Client Hooks

Install verification hooks for Claude Code, Codex, Cursor, Google Antigravity, and Git in one step:

```bash
# Preview planned hook writes
unsloppy ai hooks --provider all --dry-run

# Apply hooks for all detected clients (or pass --provider git|claude|codex|cursor|antigravity)
unsloppy ai hooks --provider all
```

## 7. Wire AI Agent Harnesses & MCP (46 AI Clients)

Sync the canonical `ai/` rules, skills, and reviewer agents to Antigravity, Claude Code, Codex, and Cursor, and register the MCP server across any of the 46 AI clients supported by `mcp-dock-lib-rs` `v0.4.0`:

```bash
# Generate plugin manifests, .agents/ rules & discovery files, skills/, and agents/
unsloppy ai sync

# Register MCP server across all detected clients (preview first with --dry-run)
unsloppy mcp install --provider all --dry-run
unsloppy mcp install --provider antigravity --scope project

# Check registration status across detected clients + companion tokensave
unsloppy mcp status
```

See [`docs/MCP_SERVER.md`](MCP_SERVER.md) for the full MCP tool catalog and [`docs/ANTIGRAVITY.md`](ANTIGRAVITY.md) for Google Antigravity-specific workflows.

## 8. CI Integration (GitHub Actions)

Use `--format github` for inline PR annotations or `--format sarif` for GitHub Code Scanning:

```yaml
- name: Run unsloppy static audit
  run: unsloppy check --strict --format github

- name: Verify AI harness sync
  run: unsloppy ai sync --check

- name: Run full verification gate
  run: unsloppy gate --phase pre-pr --strict --require-untainted --receipt .unsloppy/receipt.json
```
