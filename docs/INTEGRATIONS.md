# Toolchain & Companion Integrations

`unsloppy` integrates with seven specialized tools across structural architecture linting, deterministic AI-slop linting, shared Rust build caching, semantic code-graph indexing, AI UI/copy slop filtering, multi-client MCP registration, and CLI ergonomics.

---

## 1. `deslop-please` (v0.3.0+) — Multi-Language Structural Architecture Linter

- **Role in `unsloppy`**: Users do not need to run standalone `deslop-please` separately—`unsloppy` runs `deslop-please` automatically inside `unsloppy check` (structured `--json` ingestion into `DESLOP_PLEASE_*` findings), `unsloppy gate` (`rust_deslop_please`, `go_deslop_please`, `ts_deslop_please`), `unsloppy doctor` (`>= 0.3.0` version check), and receipt provenance.
- **Lints Covered (7)**: `module-cycle`, `tangle`, `field-leak`, `shallow-module`, `wide-directory`, `long-file`, and `time-in-test` (all mapped to `DESLOP_PLEASE_<LINT>` findings with tailored `Why`/`Fix` guidance, preserved `key` and `notes`, and `tool = "deslop-please"`).
- **Languages Detected (8)**: Rust (`Cargo.toml`), TypeScript/JavaScript (`package.json`, `tsconfig.json`, `jsconfig.json`), Go (`go.mod`, `go.work`), Python (`pyproject.toml`, `requirements.txt`, `setup.py`, `setup.cfg`, `Pipfile`), Swift (`Package.swift`), Java/Kotlin (`pom.xml`, `build.gradle*`, `settings.gradle*`), and C++ (`CMakeLists.txt`, `compile_commands.json`, `meson.build`).

### Installation / Upgrade

```bash
cargo install deslop-please --locked
# Upgrade from < 0.3.0:
cargo install deslop-please --locked --force
```

### How `unsloppy` Integrates It

1. **`unsloppy doctor`**: Parses `deslop-please --version` via system-toolchain probing and verifies `>= 0.3.0`. Missing or `< 0.3.0` binaries are reported as `DEGRADED` with the exact install/upgrade command (`cargo install deslop-please --locked --force`).
2. **`unsloppy check`**:
   - Passes `--json`, optional `--lang`, Rust configuration flags from `unsloppy.toml` / `mise.toml` / `UNSLOPPY_*` (`--features`, `--all-features`, `--no-default-features`, `--target`), `--ignore <lint>` for every `DESLOP_PLEASE_*` entry in `disabled_rules`, and `--allow .deslop-please.allow` when present.
   - Surfaces stale allowlist entries (`fixed_allowed > 0`) as `DESLOP_PLEASE_FIXED_ALLOWED` warnings pointing to `deslop-please --update-allow .deslop-please.allow`.
3. **`unsloppy gate`**: Runs `rust_deslop_please`, `go_deslop_please`, and `ts_deslop_please` in `D1`, honoring `disabled_rules` (`--ignore`), `.deslop-please.allow`, Rust feature/target flags, and surfacing stale-allow `note:` lines. Missing or `< 0.3.0` binaries degrade transparently (tainting the receipt instead of silently passing).
4. **Receipt Provenance**: Records the exact `deslop-please` version string in `.unsloppy/receipt.json`.

---

## 2. `deslopfy` (v0.5.0+) — Deterministic AI-Slop Rust Linter

- **Repository**: <https://github.com/Miki000000/deslopfy>
- **Role in `unsloppy`**: Runs inside `unsloppy check` (`--format json`, plus `--changed-since HEAD` when `--changed` is used in a git repo) and as the `rust_deslopfy` step in the Rust `D1` verification gate (`unsloppy gate`), complementing `clippy` and `unsloppy`'s D0 static rules with additional deterministic Rust slop and bug-pattern detectors, baseline ratchet checks, and receipt provenance.

### Installation / Upgrade

```bash
cargo install deslopfy --locked
# Upgrade from < 0.5.0:
cargo install deslopfy --locked --force
```

### How `unsloppy` Integrates It

1. **`unsloppy doctor`**: Probes `cargo-deslopfy --version` (and `cargo deslopfy --version`), checks `>= 0.5.0`, and reports active `deslopfy.toml` / `deslopfy-baseline.toml` files (marking `< 0.5.0` or missing binaries `DEGRADED` with exact upgrade/install commands).
2. **`unsloppy check`**: Runs `cargo-deslopfy deslopfy --format json` (with `--changed-since HEAD` under `--changed`) whenever `Cargo.lock`, `deslopfy.toml`, or `deslopfy-baseline.toml` exists. Normalizes findings to `DESLOPFY_*` (honoring `disabled_rules`), surfaces `stale_baseline` count drops (`baseline X -> now Y`, pointing to `cargo deslopfy baseline`), and surfaces `disabled_core` entries with their configured reason.
3. **`unsloppy gate`**: Executes `deslopfy` as the `rust_deslopfy` step during `post-build` and `pre-pr` phases, surfacing disabled-core warnings on pass and flagging stale `deslopfy-baseline.toml` counts on failure. Missing or `< 0.5.0` binaries mark the step `DEGRADED` and taint the receipt.
4. **Receipt Provenance**: Records the `cargo-deslopfy` version string in `.unsloppy/receipt.json` alongside `rustc`, `cargo`, `deslop-please`, and `clippy`.
5. **Skipping Explicitly**: If you must bypass it temporarily, pass `--skip rust_deslopfy` (which transparently marks the receipt `TAINTED`).

### Project Configuration (`deslopfy.toml` & `deslopfy-baseline.toml`)

Customize rules per repository in `deslopfy.toml` and snapshot legacy debt via `cargo deslopfy baseline` (`deslopfy-baseline.toml`):

```toml
[rules]
# Values: "on", "off", or { off = "<reason>" } (core rules require a reason)
some_rule = "on"
another_rule = { off = "Intentional FFI layout required by C ABI" }
```

---

## 3. `mr-boxington` (`mbx`) & `mise` — Shared Cargo Build Cache & Toolchain Management

- **Documentation**: <https://mr-boxington.jdx.dev/setup>
- **Repository**: <https://github.com/jdx/mr-boxington>
- **Role in `unsloppy`**: Shares compiled Rust artifacts across git worktrees, projects, and CI runs with automatic disk-budgeted `target/` pruning and memory-aware parallel scheduling—with zero background daemon.

### Installation & Setup

```bash
# Standalone Cargo (uses system Rust 1.100+)
cargo install mbx --locked
mbx setup
mbx doctor
```

If you use `mise` (`2026.9.2+`), you can alternatively enable `mr-boxington` via `mise`:

```bash
mise use --global --tool-option mr_boxington=true rust mr-boxington
```

### How `unsloppy` Integrates It

1. **`unsloppy doctor`**:
   - Probes `mbx --version` and runs `mbx doctor` using your **system toolchain** (never forcing a separate `rust-toolchain.toml` download).
   - **Conflict Guard**: Warns if a non-`mbx` `RUSTC_WRAPPER` (such as `sccache`) is configured alongside an active `mbx` setup, preventing double-wrapping or cache thrashing.
   - Prioritizes `mbx` alongside `kache`/`sccache` when diagnosing multi-worktree Cargo builds.
2. **`mise` Integration (`unsloppy doctor`, layered config & `mise.toml`)**: Probes `mise --version`, checks for project `mise.toml` / `.mise.toml`, reads `[env]` `UNSLOPPY_*` overrides into `unsloppy`'s layered configuration, and reports whether `mr_boxington = true` is active. This repository ships a root `mise.toml` that uses your system Rust toolchain with ready-to-run tasks (`mise run ci`, `mise run pre-commit`, `mise run build`, `mise run build:release`, `mise run test`, `mise run clippy`, `mise run fmt`, `mise run check`, `mise run doctor`, `mise run unsloppy:ai-sync`).
3. **Receipt Provenance**: Records the `mbx` version in `.unsloppy/receipt.json`.

### Useful `mbx` Diagnostics

```bash
mbx doctor           # verify cache and wrapper health
mbx explain --last   # inspect why the last Cargo invocation hit or missed cache
mbx gc --dry-run     # preview disk-budgeted target/ pruning
```

---

## 4. `tokensave` — Semantic Code-Graph CLI & MCP Companion

- **Repository**: <https://github.com/tokensave-dev/tokensave-cli>
- **Documentation**: <https://docs.tokensave.dev>
- **Role in `unsloppy`**: Indexes your repository into a local `.tokensave/` libSQL semantic code graph (50+ languages, 80+ MCP tools) so AI coding agents can query symbols, call graphs, and references with minimal token overhead while `unsloppy` enforces deterministic verification guardrails.

### Installation & Setup

```bash
# Install via Cargo, cargo-binstall, or Homebrew
cargo install tokensave
# or: cargo binstall tokensave
# or: brew install aovestdipaperino/tap/tokensave

# Initialize and sync the repository index
tokensave init
tokensave sync
```

### How `unsloppy` Integrates It

1. **Walker Exclusion (`core-scanner`)**: `.tokensave` is in `DEFAULT_SKIP_DIRS`, so local libSQL graph artifacts are never scanned by D0 static rules.
2. **`unsloppy doctor`**: Probes `tokensave --version` and checks whether `.tokensave/` is initialized in the workspace.
3. **`unsloppy mcp status`**: Reports `tokensave` installation and index status alongside all detected MCP clients.
4. **`unsloppy mcp print --with-tokensave`**: Emits combined MCP server configurations containing both `unsloppy` and `tokensave` (`tokensave serve`) for Claude Code, Codex, Cursor, and Google Antigravity.

```bash
# Print a combined unsloppy + tokensave MCP config for Antigravity
unsloppy mcp print --client antigravity --with-tokensave

# Check semantic quality diff between branches
tokensave quality-diff --base main --target HEAD --json --fail-on regression
```

---

## 5. `anti-slop` — AI UI, Copy, Accessibility & Comment Slop Filter

- **Repository**: <https://github.com/miqdadbadjuber/anti-slop>
- **Role in `unsloppy`**: Complements `unsloppy`'s deterministic `D0`/`D1`/`D2` code verification with `A1` filtering for generic AI-generated UI designs (nested boxes, placebo controls, fake stats), copywriting, accessibility, mobile responsiveness, and noisy code comments. It is a filter rather than a style guide—pair it with a workspace `DESIGN.md` for visual direction.

### Installation

Choose the route matching your workflow (note: the npm package is `antislop-ai`, not `antislop`):

```bash
# Interactive installer (supports 17+ coding agents, project or global scope)
npx antislop-ai

# Persist mode preference ("during" or "after") and update later
npx antislop-ai --mode during
npx antislop-ai --update

# Google Antigravity plugin
agy plugin install https://github.com/miqdadbadjuber/anti-slop

# Claude Code plugin
/plugin marketplace add https://github.com/miqdadbadjuber/anti-slop
/plugin install antislop@anti-slop

# Codex plugin
codex plugin marketplace add miqdadbadjuber/anti-slop
codex plugin add antislop@anti-slop

# Cursor plugin
agent plugin marketplace add https://github.com/miqdadbadjuber/anti-slop
```

### Modular Skills Included in `anti-slop`

- `antislop`: Core filter (40 rules across 3 tiers, Liveliness Toolkit, mandatory Delivery Gate PASS/FAIL report).
- `antislop-ui`: Layout, color, components, decoration, motion, nested boxes, and placebo controls.
- `antislop-copywriting`: Headlines, CTAs, tone, fake metrics, and anti-AI prose hygiene.
- `antislop-human`: Contrast, keyboard navigation, focus states, and interaction affordances (includes WCAG contrast checker).
- `antislop-layoutmobile`: Responsive reflow, breakpoints, overflow, and tap targets.
- `antislop-code`: Trims generic AI-slop code comments while keeping meaningful ones.
- `antislop-pixel`: Reference measurement from screenshots/links into HTML/CSS or a measured `DESIGN.md`.

### How `unsloppy` Integrates It

1. **`unsloppy doctor`**: Detects project and global `anti-slop` installations (`.agents/skills/antislop/SKILL.md`, `.claude/skills/antislop/SKILL.md`, `.cursor/skills/antislop/SKILL.md`, `.codex/skills/antislop/SKILL.md`, `skills/antislop/SKILL.md`, `antislop.md`, `~/.gemini/config/plugins/antislop/`, `~/.agents/skills/antislop/SKILL.md`, `~/.config/antislop/settings.json`), reads its `VERSION` (`v4.1.0+`), saved preference (`during`/`after`/`ask`), detects `skills/antislop-human/contrast-check.py`, and notes whether `DESIGN.md` is present.
2. **`unsloppy check`**:
   - Ingests unresolved `R-01..R-40` and `Delivery Gate` failures from the latest `anti-slop/audit-*.md` report as `ANTISLOP_*` findings (`Layer::AiAuditA1`), honoring `disabled_rules` in `unsloppy.toml`.
   - Automatically detects UI/web projects (React/Next/Vue/Svelte/Astro/Vite/Tailwind/`index.html`) and emits `ANTISLOP_R_37` when `DESIGN.md` is missing (can be disabled via `disabled_rules = ["ANTISLOP_R_37"]`).
3. **Antigravity Guardrails**: `.agents/rules/deslop-guardrails.md` pairs `anti-slop`'s Delivery Gate on UI/copy/comment tasks with `unsloppy`'s deterministic verification receipt.

---

## 6. `mcp-dock-lib-rs` (`v0.4.0`) — 46-Client MCP Installer & Drift Inspector

- **Repository**: <https://github.com/MustCodeAl/mcp-dock-lib-rs>
- **Role in `unsloppy`**: Powers `unsloppy mcp install`, `unsloppy mcp uninstall`, `unsloppy mcp status`, `unsloppy mcp print`, and `unsloppy install --mcp` across **46 verified AI clients** (IDEs, JetBrains, Neovim/MCPHub, terminals, CLIs, and desktop apps including Google Antigravity, Claude Code, Codex, Cursor, VS Code, Windsurf, Zed, Trae/Trae CN, Raycast, Warp, Crush, oterm, and Rovo Dev) with atomic backup writes and binary-drift detection.

---

## 7. `usage-rs` (`7.6`) — Declarative CLI, Completions, Man Pages & Usage KDL Spec

- **Documentation**: <https://usage.jdx.dev/rust/>
- **Repository**: <https://github.com/jdx/usage>
- **Role in `unsloppy`**: Powers `crates/cli-app` with derive-based parsing (`#[derive(Cli, Args, Subcommands, ValueEnum, ArgGroup, Config)]`), strict unknown-flag rejection (`unknown_flags = "error"`), zero-drift shell completions, generated man pages (`man/man1/unsloppy.1`), and portable Usage KDL specification output (`completions/unsloppy.usage.kdl`).

### Capabilities Unlocked

- **Shell Completions**: `unsloppy completions <bash|zsh|fish|powershell|elvish>` generates up-to-date completion scripts directly from the compiled CLI schema.
- **Portable Usage Spec**: `unsloppy spec` (alias `usage`) prints the Usage KDL specification, verified in CI against `completions/unsloppy.usage.kdl`, `man/man1/unsloppy.1`, and `docs/CLI_REFERENCE.md`.
- **Strict Validation**: Unknown flags on any subcommand exit `1` with actionable `--help` guidance on stderr.
