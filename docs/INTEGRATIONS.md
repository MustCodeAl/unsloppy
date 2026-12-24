# Toolchain & Companion Integrations

`unsloppy` integrates with **7 core companions** (structural architecture linting, deterministic AI-slop linting, shared Rust build caching, semantic code-graph indexing, AI UI/copy filtering, 46-client MCP management, and declarative CLI ergonomics) plus **16 deep Rust and workflow verification tools** across `unsloppy doctor`, `unsloppy check`, and `unsloppy gate`.

---

## 1. Core Companions (7 Tools)

### 1.1 `deslop-please` (v0.3.0+) — Multi-Language Structural Architecture Linter

- **Role in `unsloppy`**: You do not need to run `deslop-please` standalone—`unsloppy` orchestrates it automatically in `unsloppy check` (structured `--json` ingestion into `DESLOP_PLEASE_*` findings), `unsloppy gate` (`rust_deslop_please`, `go_deslop_please`, `ts_deslop_please`), `unsloppy doctor` (`>= 0.3.0` semver check), and receipt provenance.
- **Lints Covered (7)**: `module-cycle`, `tangle`, `field-leak`, `shallow-module`, `wide-directory`, `long-file`, and `time-in-test` (all mapped to `DESLOP_PLEASE_<LINT>` findings with tailored `Why`/`Fix` guidance, preserved `key` and `notes`, and `tool = "deslop-please"`).
- **Languages Detected (8)**: Rust (`Cargo.toml`), TypeScript/JavaScript (`package.json`, `tsconfig.json`, `jsconfig.json`), Go (`go.mod`, `go.work`), Python (`pyproject.toml`, `requirements.txt`, `setup.py`, `setup.cfg`, `Pipfile`), Swift (`Package.swift`), Java/Kotlin (`pom.xml`, `build.gradle*`, `settings.gradle*`), and C++ (`CMakeLists.txt`, `compile_commands.json`, `meson.build`).

```bash
cargo install deslop-please --locked
# Upgrade from < 0.3.0:
cargo install deslop-please --locked --force
```

#### How `unsloppy` Integrates & Probes It

1. **`unsloppy doctor`**: Parses `deslop-please --version` via `parse_semver_triple` and requires `>= 0.3.0`. Missing or `< 0.3.0` binaries report `DEGRADED` with `cargo install deslop-please --locked --force`.
2. **`unsloppy check`**:
   - Passes `--json`, optional `--lang`, Rust flags from `unsloppy.toml` / `mise.toml` / `UNSLOPPY_*` (`--features`, `--all-features`, `--no-default-features`, `--target`), `--ignore <lint>` for every `DESLOP_PLEASE_*` entry in `disabled_rules`, and `--allow .deslop-please.allow` when present.
   - Surfaces stale allowlist entries (`fixed_allowed > 0`) as `DESLOP_PLEASE_FIXED_ALLOWED` warnings pointing to `deslop-please --update-allow .deslop-please.allow`.
3. **`unsloppy gate`**: Runs `rust_deslop_please`, `go_deslop_please`, and `ts_deslop_please` in `D1`, surfacing `note:` lines on stale allow entries and tainting the receipt (`DEGRADED`) if `< 0.3.0` or missing.
4. **Receipt Provenance**: Records the exact `deslop-please` version string in `toolchain_versions` inside `.unsloppy/receipt.json`.

**Troubleshooting**:
- *Stale `.deslop-please.allow` warning*: Run `deslop-please --update-allow .deslop-please.allow` after resolving previously allowlisted issues.
- *Ignoring one lint*: Add `"DESLOP_PLEASE_WIDE_DIRECTORY"` (or any of the 7 `DESLOP_PLEASE_*` IDs) to `disabled_rules` in `unsloppy.toml`; `unsloppy` translates it automatically into `--ignore wide-directory`.

---

### 1.2 `deslopfy` (v0.5.0+) — Deterministic AI-Slop Rust Linter

- **Repository**: <https://github.com/Miki000000/deslopfy>
- **Role in `unsloppy`**: Runs inside `unsloppy check` (`--format json`, plus `--changed-since HEAD` when `--changed` is passed in a git repo) and as `rust_deslopfy` in the Rust `D1` verification gate, complementing Clippy and `unsloppy`'s 54 native Rust rules with additional deterministic slop detectors and baseline ratchets.

```bash
cargo install deslopfy --locked
# Upgrade from < 0.5.0:
cargo install deslopfy --locked --force
```

#### How `unsloppy` Integrates & Probes It

1. **`unsloppy doctor`**: Probes `cargo-deslopfy --version` (falling back to `cargo deslopfy --version`), checks `>= 0.5.0`, and reports active `deslopfy.toml` / `deslopfy-baseline.toml` files.
2. **`unsloppy check`**: Runs `cargo-deslopfy deslopfy --format json` (with `--changed-since HEAD` under `--changed`) whenever `Cargo.lock`, `deslopfy.toml`, or `deslopfy-baseline.toml` exists. Normalizes findings to `DESLOPFY_*` (honoring `disabled_rules`), emits `stale_baseline` warnings (`baseline X -> now Y`, pointing to `cargo deslopfy baseline`), and surfaces `disabled_core` entries with their documented reason.
3. **`unsloppy gate`**: Executes `rust_deslopfy` during `post-build` and `pre-pr` phases. Missing or `< 0.5.0` binaries mark `rust_deslopfy` `DEGRADED` and taint the receipt.
4. **Receipt Provenance**: Records `cargo-deslopfy` in `toolchain_versions`. Pass `--skip rust_deslopfy` if you must bypass it temporarily (which marks the receipt `TAINTED`).

#### Project Configuration (`deslopfy.toml` & `deslopfy-baseline.toml`)

```toml
[rules]
# Values: "on", "off", or { off = "<reason>" } (core rules require a reason)
some_rule = "on"
another_rule = { off = "Intentional FFI layout required by C ABI" }
```

**Troubleshooting**:
- *`stale_baseline` finding*: Existing debt dropped below `deslopfy-baseline.toml`. Re-snapshot with `cargo deslopfy baseline`.
- *Disabled core rule warnings*: Core rules disabled in `deslopfy.toml` must include `{ off = "<reason>" }` and are surfaced transparently by `unsloppy`.

---

### 1.3 `mr-boxington` (`mbx`) & `mise` — Shared Cargo Build Cache & Toolchain Management

- **Documentation**: <https://mr-boxington.jdx.dev/setup> · <https://github.com/jdx/mr-boxington> · <https://mise.jdx.dev>
- **Role in `unsloppy`**: Shares compiled Rust artifacts across git worktrees, projects, and CI runs with automatic disk-budgeted `target/` pruning and memory-aware parallel scheduling—with zero background daemon.

```bash
# Standalone Cargo (uses system Rust 1.100+)
cargo install mbx --locked
mbx setup
mbx doctor

# Or via mise (2026.9.2+)
mise use --global --tool-option mr_boxington=true rust mr-boxington
```

#### How `unsloppy` Integrates & Probes It

1. **`unsloppy doctor` (`crates/pack-rust/src/doctor_cache.rs`)**:
   - **`mbx` probe**: Checks `mbx --version` and runs `mbx doctor` (3s timeout) to confirm the Cargo shim and shared cache are healthy.
   - **`rustc_wrapper` conflict guard**: Compares shell `RUSTC_WRAPPER`, `.cargo/config.toml` (`build.rustc-wrapper`), and `~/.cargo/config.toml`. Marks `Blocking` if env vs. project wrapper disagrees or if the wrapper binary does not exist on `PATH`; marks `Degraded` if project vs. global wrapper differs or if a non-`mbx` wrapper (`sccache`) is active alongside `mbx`.
   - **`worktree_cache` probe**: Runs `git worktree list --porcelain` and checks `CARGO_TARGET_DIR` / `[build] target-dir`. Warns (`Degraded`) if multiple worktrees share `CARGO_TARGET_DIR` (lock contention) or lack `mbx`/`kache`/`sccache`.
   - **`mise` probe**: Checks `mise --version`, detects `mise.toml` / `.mise.toml`, and inspects `mr_boxington = true`.
2. **`unsloppy gate` (`cargo_driver`)**: `rust_clippy`, `rust_doc`, and `rust_test` automatically invoke `mbx` instead of `cargo` when `mbx` is installed—unless `RUSTC_WRAPPER` is set or `UNSLOPPY_DISABLE_MBX=1` (legacy `DESLOP_DISABLE_MBX=1`) is exported.
3. **Layered Config (`mise.toml`)**: `unsloppy` reads `[settings.unsloppy]` / `[unsloppy]` and `[env]` `UNSLOPPY_*` keys from `mise.toml`, `.mise.toml`, and `mise.local.toml`.
4. **Receipt Provenance**: Records `mbx` version in `toolchain_versions`.

**Troubleshooting**:
- *`rustc_wrapper` conflict*: Unset `RUSTC_WRAPPER` and remove `build.rustc-wrapper` from `.cargo/config.toml` when using `mbx`, or export `UNSLOPPY_DISABLE_MBX=1`.
- *Debugging cache hits/misses*: Run `mbx doctor`, `mbx explain --last`, or `mbx gc --dry-run`.

---

### 1.4 `tokensave` — Semantic Code-Graph CLI & MCP Companion

- **Repository**: <https://github.com/tokensave-dev/tokensave-cli> · <https://docs.tokensave.dev>
- **Role in `unsloppy`**: Indexes 50+ languages into a local `.tokensave/` libSQL semantic code graph (80+ MCP tools) so AI agents query symbols, callers, and impact instead of reading whole files, while `unsloppy` ingests `tokensave` quality regressions into `unsloppy check`.

```bash
cargo install tokensave
# or: cargo binstall tokensave
# or: brew install aovestdipaperino/tap/tokensave

tokensave init
tokensave sync
```

#### How `unsloppy` Integrates & Probes It

1. **Walker Exclusion**: `.tokensave` is in `core-scanner`'s `DEFAULT_SKIP_DIRS`, so local libSQL databases never pollute D0 scans.
2. **`unsloppy doctor`**: Checks `tokensave --version` and whether `.tokensave/` exists (`Healthy` when both present, `Degraded` when unindexed or missing).
3. **`unsloppy check` (`companion_tokensave.rs`)**: When `tokensave` and `.tokensave/` exist, runs `tokensave quality-diff --base <base> --target HEAD --json`, `tokensave verify --json`, and `tokensave status --json`, surfacing regressions, incomplete diffs (`TOKENSAVE_INCOMPLETE_DIFF`), and stale/low-health graph signals.
4. **`unsloppy mcp`**: `unsloppy mcp status` displays `tokensave` readiness alongside MCP client registrations; `unsloppy mcp print --with-tokensave` bundles `tokensave serve` alongside `unsloppy mcp`.

---

### 1.5 `anti-slop` (v4.1+) — AI UI, Copy, Accessibility & Comment Slop Filter

- **Repository**: <https://github.com/miqdadbadjuber/anti-slop>
- **Role in `unsloppy`**: Pairs `A1` AI design/copy/accessibility/comment filtering (40 rules `R-01..R-40` + Delivery Gate) with `unsloppy`'s deterministic `D0`/`D1`/`D2` checks. Pair it with a workspace `DESIGN.md` for visual direction.

```bash
# Interactive installer (supports 17+ coding agents; package name is `antislop-ai`)
npx antislop-ai
npx antislop-ai --mode during
npx antislop-ai --update

# Or install directly as a client plugin:
agy plugin install https://github.com/miqdadbadjuber/anti-slop   # Google Antigravity
/plugin marketplace add https://github.com/miqdadbadjuber/anti-slop && /plugin install antislop@anti-slop  # Claude Code
codex plugin marketplace add miqdadbadjuber/anti-slop && codex plugin add antislop@anti-slop                # Codex
agent plugin marketplace add https://github.com/miqdadbadjuber/anti-slop                                    # Cursor
```

#### Modular Skills Included

- `antislop` (core 40 rules + Liveliness Toolkit + Delivery Gate)
- `antislop-ui` (layout, color, nested boxes, placebo controls)
- `antislop-copywriting` (headlines, CTAs, tone, fake metrics)
- `antislop-human` (WCAG contrast via `contrast-check.py`, keyboard, focus states)
- `antislop-layoutmobile` (responsive reflow, overflow, tap targets)
- `antislop-code` (trims generic AI-slop code comments)
- `antislop-pixel` (1:1 UI measurement & `DESIGN.md` extraction)

#### How `unsloppy` Integrates & Probes It

1. **`unsloppy doctor`**: Scans project paths (`.agents/skills/antislop/SKILL.md`, `.claude/skills/antislop/SKILL.md`, `.cursor/skills/antislop/SKILL.md`, `.codex/skills/antislop/SKILL.md`, `skills/antislop/SKILL.md`, `antislop.md`) and global paths (`~/.gemini/config/plugins/antislop/`, `~/.agents/skills/antislop/SKILL.md`, `~/.config/antislop/settings.json`), reads `VERSION`, saved mode (`during`/`after`/`ask`), `contrast-check.py`, and checks for `DESIGN.md`.
2. **`unsloppy check`**:
   - Ingests unresolved `R-01..R-40` and `Delivery Gate` failures from the latest `anti-slop/audit-*.md` report as `ANTISLOP_*` findings (`Layer::AiAuditA1`).
   - Detects UI/web projects (React/Next/Vue/Svelte/Astro/Vite/Tailwind/`index.html`) and emits `ANTISLOP_R_37` when `DESIGN.md` is missing (suppressible via `disabled_rules = ["ANTISLOP_R_37"]` in backend/API-only packages).

---

### 1.6 `mcp-dock-lib-rs` (`v0.4.0`) — 46-Client MCP Installer & Drift Inspector

- **Repository**: <https://github.com/MustCodeAl/mcp-dock-lib-rs>
- **Role in `unsloppy`**: Powers `unsloppy mcp install`, `unsloppy mcp uninstall`, `unsloppy mcp status`, `unsloppy mcp print`, and `unsloppy install --mcp` across **46 verified AI clients** (IDEs, JetBrains, Neovim/MCPHub, terminals, CLIs, and desktop apps) with atomic backup writes, JSONC comment safety, and binary-drift detection. See [`docs/MCP_SERVER.md`](MCP_SERVER.md).

---

### 1.7 `usage-rs` (`7.6`) — Declarative CLI, Completions, Man Pages & Usage KDL Spec

- **Documentation**: <https://usage.jdx.dev/rust/> · <https://github.com/jdx/usage>
- **Role in `unsloppy`**: Powers `crates/cli-app` with derive-based parsing (`#[derive(Cli, Args, Subcommands, ValueEnum, ArgGroup, Config)]`), strict unknown-flag rejection (`unknown_flags = "error"`), `unsloppy completions <shell>`, `man/man1/unsloppy.1`, and `completions/unsloppy.usage.kdl` (`unsloppy spec`).

---

## 2. Deep Rust & Workflow Ecosystem (`--with` & `rust_deep_checks`)

`unsloppy` integrates **16 specialized Rust security, supply-chain, formal-verification, testing, and workflow auditing tools**. All Rust tools are probed concurrently via `probe_system_tool` in `unsloppy doctor`.

### 2.1 Master Verification Ecosystem Matrix

| Tool | Install Command | `unsloppy doctor` Probe | `unsloppy gate` Step & Trigger | `unsloppy check` Ingestion (`UNSLOPPY_DEEP_FINDINGS=1` or cached JSON) | Opt-In (`--with` / `rust_deep_checks`) |
|---|---|---|---|---|---|
| **`cargo-deny`** | `cargo install cargo-deny --locked` | `cargo-deny --version` | `rust_deny` (`D1`, `post-build` & `pre-pr`; searches up to 4 parent dirs for `deny.toml`) | — | Built-in `D1` |
| **`cargo-shear` / `cargo-machete`** | `cargo install cargo-shear --locked` | `cargo-shear --version` (else `cargo-machete`) | `rust_machete` (`D1`, `post-build` & `pre-pr`) | — | Built-in `D1` |
| **`cargo-nextest`** | `cargo install cargo-nextest --locked` | `cargo-nextest --version` | `rust_test` (`D1`, `post-build` & `pre-pr`; runs `nextest` + doctests, else `cargo test`) | — | Built-in `D1` |
| **`cargo-semver-checks`** | `cargo install cargo-semver-checks --locked` | `cargo-semver-checks --version` (when publishable `src/lib.rs` + `v*` tag exist) | `rust_semver_checks` (`D1`, auto in `pre-pr` on publishable libs with `v*` tags) | — | Auto in `pre-pr` |
| **`cargo-audit`** | `cargo install cargo-audit --locked` | `cargo-audit --version` | `rust_audit` (`D1`, auto in `pre-pr` + `Cargo.lock`, or opt-in) | `CARGO_AUDIT_<ADVISORY>` (`cargo audit --json` / `.unsloppy/cargo-audit.json`) | `--with audit` |
| **`cargo-vet`** | `cargo install cargo-vet --locked` | `cargo-vet --version` | `rust_vet` (`D1`, auto in `pre-pr` + `supply-chain/config.toml`, or opt-in) | `CARGO_VET_UNAUDITED_CRATE` (`cargo vet --output-format json` / `.unsloppy/cargo-vet.json`) | `--with vet` |
| **`cargo-hakari`** | `cargo install cargo-hakari --locked` | `cargo-hakari --version` | `rust_hakari` (`D1`, auto in `pre-pr` + `.config/hakari.toml`, or opt-in) | `CARGO_HAKARI_VERIFY_DRIFT` (`cargo hakari verify`) | `--with hakari` |
| **`cargo-geiger`** | `cargo install cargo-geiger --locked` | `cargo-geiger --version` | `rust_geiger` (`D1`, opt-in; runs `cargo geiger --all-targets [features]`) | `CARGO_GEIGER_UNSAFE_USED` (`cargo geiger --output-format Json` / `.unsloppy/cargo-geiger.json`) | `--with geiger` |
| **`cargo-kani`** | `cargo install --locked kani-verifier && cargo kani setup` | `cargo-kani --version` (when `#[kani::proof]` exists) | `rust_kani` (`D2`, auto in `pre-pr` when `#[kani::proof]` harnesses exist) | — | Auto in `pre-pr` |
| **`cargo-llvm-cov`** | `cargo install cargo-llvm-cov --locked && rustup component add llvm-tools-preview` | `cargo-llvm-cov --version` | `rust_llvm_cov` (`D2`, opt-in or `pre-pr` + `rust_min_coverage_lines`) | `CARGO_LLVM_COV_LOW_COVERAGE` (defaults `< 80%` or `rust_min_coverage_lines` / `.unsloppy/llvm-cov.json`) | `--with llvm-cov` |
| **`cargo-careful`** | `cargo install cargo-careful --locked && rustup component add rust-src --toolchain nightly` | `cargo-careful --version` | `rust_careful` (`D2`, opt-in; runs `cargo careful test --workspace [features]`) | `CARGO_CAREFUL_UB_OR_PANIC` (cached `.unsloppy/cargo-careful.log`) | `--with careful` |
| **`cargo-mutants`** | `cargo install cargo-mutants --locked` | `cargo-mutants --version` | `rust_mutants` (`D2`, opt-in; runs `cargo mutants --workspace --no-times [features]`) | `CARGO_MUTANTS_MISSED_MUTANT` (`mutants.out/missed.txt` / `.unsloppy/cargo-mutants-missed.txt`) | `--with mutants` |
| **`cargo-anneal`** | `cargo install --locked cargo-anneal && cargo anneal setup` | `cargo-anneal --version` | `rust_anneal` (`D2`, auto in `pre-pr` + `anneal.toml`, or opt-in) | `CARGO_ANNEAL_PROOF_FAILED`, `CARGO_ANNEAL_ASSUMED_OBLIGATION` (`cargo anneal verify` / `.unsloppy/cargo-anneal.json`) | `--with anneal` |
| **`zizmor`** | `brew install zizmor` or `cargo install zizmor --locked` | `zizmor --version` (when `.github/workflows/*.{yml,yaml}` exists) | `gha_zizmor` (`D1`, auto in `pre-pr` when `.github/workflows` exists) | — (complemented by native `CORE_GHA_*` rules) | Auto in `pre-pr` |
| **`rust-anything`** | `cargo install rust-anything` or `npm install -g rust-anything` (`rust-anything setup`) | `rust-anything --version` | `rust_anything` (`D2`, auto in `pre-pr` + `.rust-anything` / `rust-anything.toml`, or opt-in) | `RUST_ANYTHING_*` (`rust-anything obligations . --check` / `.unsloppy/rust-anything.json`) | `--with rust-anything` |
| **`fast-anything`** | `npm i -g @el4cteo/fast-anything` (`fast-anything doctor`) | `fast-anything --version` | `fast_anything` (`D2`, auto in `pre-pr` + `.fast-anything` / `fast-anything.json`, or opt-in) | `FAST_ANYTHING_*` (`fast-anything check` / `.unsloppy/fast-anything.json`) | `--with fast-anything` |

### 2.2 Enabling Deep Checks via CLI or Config

Run selected deep checks on demand with `--with` (or `--with all` for all 10 opt-in deep steps):

```bash
# Run security, coverage, and UB checks in a pre-pr gate
unsloppy gate --phase pre-pr --with audit,geiger,llvm-cov,careful --receipt .unsloppy/receipt.json

# Run every deep check (audit, geiger, llvm-cov, careful, mutants, anneal, hakari, vet, rust-anything, fast-anything)
unsloppy gate --phase pre-pr --with all --receipt .unsloppy/receipt.json
```

Or persist deep checks and coverage floors in `unsloppy.toml`:

```toml
rust_deep_checks = ["audit", "geiger", "llvm-cov", "hakari", "vet"]
rust_min_coverage_lines = 85
```

### 2.3 Caching Heavy Companion Reports for Sub-Second `unsloppy check`

To keep `unsloppy check` sub-second by default, heavy deep tools (`cargo-audit`, `cargo-vet`, `cargo-hakari`, `cargo-geiger`, `cargo-anneal`, `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`, `rust-anything`, `fast-anything`) do **not** run live on every `unsloppy check` unless you either:
1. Write their structured JSON/log reports into `.unsloppy/` (`cargo-audit.json`, `cargo-vet.json`, `cargo-geiger.json`, `cargo-anneal.json`, `llvm-cov.json`, `cargo-mutants-missed.txt` or `mutants.out/missed.txt`, `cargo-careful.log`, `rust-anything.json`, `fast-anything.json`)—`unsloppy check` ingests cached reports automatically!
2. Or export `UNSLOPPY_DEEP_FINDINGS=1` (legacy `DESLOP_DEEP_FINDINGS=1`) to run live fast probes (20s timeout per tool) during `unsloppy check`.
3. Conversely, export `UNSLOPPY_SKIP_EXTERNAL_FINDINGS=1` to isolate `unsloppy`'s built-in `D0` scanners from external companion subprocesses.

### 2.4 Accepted `--with` / `rust_deep_checks` Aliases

`parse_rust_deep_checks` and `merge_with_steps` normalize names case-insensitively:
- `audit` (`cargo-audit`, `rust_audit`)
- `geiger` (`cargo-geiger`, `rust_geiger`)
- `llvm-cov` (`llvm_cov`, `cargo-llvm-cov`, `rust_llvm_cov`, `cov`, `coverage`)
- `careful` (`cargo-careful`, `rust_careful`)
- `mutants` (`cargo-mutants`, `rust_mutants`)
- `anneal` (`cargo-anneal`, `rust_anneal`)
- `hakari` (`cargo-hakari`, `cargo_hakari`, `rust_hakari`)
- `vet` (`cargo-vet`, `rust_vet`)
- `rust-anything` (`rust_anything`)
- `fast-anything` (`fast_anything`)
- `all` (expands to all 10 entries above)
