# Configuration Reference

`unsloppy` loads repository settings from a **6-layer configuration hierarchy** with strict lowest-to-highest precedence, fail-loud unknown-key validation (`#[serde(deny_unknown_fields)]`), and transparent read fallbacks for legacy `deslop` files and environment variables.

---

## 1. Precedence Layers (Lowest to Highest)

`load_repo_config_with_sources` in `crates/core-contract/src/config.rs` evaluates configuration sources in the following order, where each higher layer overrides scalar and list fields set by lower layers:

| Precedence | Layer | Resolved Paths / Sources | Notes |
|---:|---|---|---|
| 1 | **Built-in defaults** | `RepoConfig::default()` | `max_prod_file_lines = 800`, auto-detected `languages`, `RustFeatureSelection::Default`, empty exclude/disabled lists |
| 2 | **User global config** | `$XDG_CONFIG_HOME/unsloppy/config.toml` or `$XDG_CONFIG_HOME/unsloppy/unsloppy.toml` (falls back to `~/.config/...` or `%USERPROFILE%\.config\...`) | First existing file in that pair wins |
| 3 | **Project `mise` files** | `mise.toml`, `.mise.toml`, `mise.local.toml` | Reads `[settings.unsloppy]` (or top-level `[unsloppy]`) plus `[env]` `UNSLOPPY_*` / `DESLOP_*` keys in that file order |
| 4 | **Project config** | `$UNSLOPPY_CONFIG` (or `$DESLOP_CONFIG`), else first existing of: `unsloppy.toml`, `.unsloppy/config.toml`, `.unsloppy.toml`, `deslop.toml` | When `$UNSLOPPY_CONFIG` is non-empty, it bypasses file discovery |
| 5 | **Project local overrides** | `unsloppy.local.toml`, `.unsloppy/config.local.toml` | Intended for gitignored developer overrides; both files are applied in order if present |
| 6 | **Process environment** | `UNSLOPPY_*` (with `DESLOP_*` fallback) | Highest precedence; overrides all file and `mise` settings |

### Merge & Validation Rules

- **Unknown-key rejection**: Every TOML config file (and `mise` `[settings.unsloppy]` / `[unsloppy]` table) is deserialized with `#[serde(deny_unknown_fields)]`. An unknown key immediately errors with the full list of allowed keys.
- **Overwrite vs. additive fields**:
  - Scalar and array fields (`languages`, `max_prod_file_lines`, `layer_order`, `crate_order`, `ts_layer_order`, `ts_tla_specs`, `exclude_dirs`, `disabled_rules`, `wire_dto_types`, `wire_client_dirs`, `rust_features`, `rust_all_features`, `rust_no_default_features`, `rust_target`, `rust_deep_checks`, `rust_min_coverage_lines`) **overwrite** lower layers when specified.
  - `max_prod_file_lines_by_lang` **overlays** per-language keys (`BTreeMap::extend`) across layers.
  - `[[custom_rules]]` **appends** rule entries across layers (`Vec::extend`).
- **Mutually exclusive Cargo feature flags**: Setting `rust_all_features = true` together with a non-empty `rust_features` or `rust_no_default_features = true` is rejected as an invalid configuration.

Inspect the exact active sources and resolved values for any directory with:

```bash
unsloppy config
unsloppy config --cwd /path/to/repo
unsloppy config --json
```

---

## 2. TOML Key Reference

All 18 top-level keys accepted in `unsloppy.toml` (and global/local/mise config tables):

| Key | Type | Default | Allowed / Constraints | Effect | Example |
|---|---|---|---|---|---|
| `languages` | `Vec<String>` | `[]` (auto-detect) | `"rust"` (`"rs"`), `"go"` (`"golang"`), `"typescript"` (`"ts"`), `"wire"` (`"cross-wire"`), `"agnostic"` (`"core"`) | Explicitly enables language packs instead of auto-detecting from repository manifests. Deduplicates preserving order. | `languages = ["rust", "typescript"]` |
| `max_prod_file_lines` | `usize` | `800` | Integer `>= 1` | Maximum production line count before `CORE_LARGE_FILE` warns. Counts non-test production lines (skips Rust `#[cfg(test)]` blocks). | `max_prod_file_lines = 600` |
| `max_prod_file_lines_by_lang` | `BTreeMap<String, usize>` | `{}` | Language keys (`rust`, `go`, `typescript`, `wire`, `agnostic`); values `>= 1` | Per-language override for `max_prod_file_lines` (`RepoConfig::max_lines_for`). | `[max_prod_file_lines_by_lang]`<br>`go = 450` |
| `layer_order` | `Vec<String>` | `[]` | Crate name prefixes (lowest to highest layer) | Enforces strictly lower-triangular crate prefix layering in `unsloppy dsm` and `CORE_BOUNDARY_DAG`. | `layer_order = ["core", "pack", "ai", "mcp", "cli"]` |
| `crate_order` | `Vec<String>` | `[]` | Exact workspace Cargo package names (lowest to highest) | Enforces explicit topological crate ordering in `unsloppy dsm` and `CORE_BOUNDARY_DAG` (`matrix[i][j]` must have `j < i`). | `crate_order = ["core-contract", "core-io", "cli-app"]` |
| `ts_layer_order` | `Vec<String>` | `[]` | Directory segments or `sub/path` prefixes (lowest to highest; requires `>= 2` entries to activate) | Enforces TypeScript/TSX import direction in `TS_ARCH_BOUNDARY`; importing a layer listed later fails. Resolves `./`, `../`, `@/`, and `~/`. | `ts_layer_order = ["domain", "app", "ui"]` |
| `ts_tla_specs` | `Vec<String>` | `[]` | Workspace-relative paths (no traversal outside root or symlinks) | Explicit TypeScript/TLA+ (`tla-ts`) model specs checked by `ts_tla` in `pre-pr`, in addition to auto-discovered `*.tla.{ts,tsx,mts,js,mjs}` and `*.tla`+`.cfg`. Missing/invalid entries fail `pre-pr`. | `ts_tla_specs = ["specs/state.tla.ts"]` |
| `exclude_dirs` | `Vec<String>` | `[]` | Relative directory prefixes (merged alongside built-in skipped dirs) | Skips matching directories during file walking (`discover_files`) and companion finding filtering. Built-in skipped dirs always include `.git`, `target`, `node_modules`, `dist`, `build`, `vendor`, `.unsloppy`, `.deslop`, `.ohmyrust`, `.tokensave`. | `exclude_dirs = ["tests/fixtures", "generated"]` |
| `disabled_rules` | `Vec<String>` | `[]` | Exact rule IDs (e.g. `RUST_CLONE_DENSITY`, `DESLOP_PLEASE_TANGLE`) | Suppresses matching rule IDs across `core-scanner`, language packs, and companion tools. `DESLOP_PLEASE_*` IDs are also translated to `deslop-please --ignore <lint>`. | `disabled_rules = ["RUST_PUBLIC_STRING_ERROR"]` |
| `wire_dto_types` | `Vec<String>` | `[]` | Struct / type identifiers | Enables `WirePack` detection and enforces exhaustive destructuring (forbidding `..` wildcards) on listed DTO types (`WIRE_EXHAUSTIVE_DESTRUCTURE`). | `wire_dto_types = ["SessionEvent", "UserDto"]` |
| `wire_client_dirs` | `Vec<String>` | `[]` | Relative frontend directory prefixes | Enables `WirePack` detection and permits raw `fetch("/api/...")` calls only inside these directories (`WIRE_RAW_RPC_CALL`). | `wire_client_dirs = ["web/src/api"]` |
| `rust_features` | `Vec<String>` | `[]` | Cargo feature names | Passes `--features <csv>` to `rust_clippy`, `rust_test`, `rust_doc`, `rust_geiger`, `rust_llvm_cov`, `rust_careful`, `rust_mutants`, and `deslop-please`. | `rust_features = ["serde", "tokio"]` |
| `rust_all_features` | `bool` | `false` | `true` or `false` | Passes `--all-features` to Rust gate steps and `deslop-please`. Cannot combine with `rust_features` or `rust_no_default_features = true`. | `rust_all_features = true` |
| `rust_no_default_features` | `bool` | `false` | `true` or `false` | Passes `--no-default-features` to Rust gate steps and `deslop-please`. | `rust_no_default_features = true` |
| `rust_target` | `Option<String>` | `None` | Non-empty Cargo target triple (no whitespace, no leading `-`) | Passes `--target <triple>` to `deslop-please` during Rust checks and gate runs. | `rust_target = "x86_64-unknown-linux-gnu"` |
| `rust_deep_checks` | `Vec<String>` | `[]` | `audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `anneal`, `hakari`, `vet`, `rust-anything`, `fast-anything`, `all` (plus aliases below) | Automatically enables deep Rust gate steps in `post-build`/`pre-pr` without passing `--with` on every invocation. | `rust_deep_checks = ["audit", "geiger"]` |
| `rust_min_coverage_lines` | `Option<u8>` | `None` | Integer `1..=100` | Passes `--fail-under-lines <N>` to `cargo llvm-cov` in `rust_llvm_cov` and sets the `CARGO_LLVM_COV_LOW_COVERAGE` threshold (defaults to `80%` if unset when `llvm-cov` runs). | `rust_min_coverage_lines = 85` |
| `custom_rules` | `Vec<RawCustomRule>` | `[]` | Array of `[[custom_rules]]` tables | Declares project-specific deterministic D0 rules evaluated on production source lines. | See Section 3 |

### Accepted Aliases for `rust_deep_checks` (and `--with`)

`parse_rust_deep_checks` in `crates/core-contract/src/config.rs` normalizes entries case-insensitively:

| Canonical Value | Accepted Aliases |
|---|---|
| `audit` | `cargo-audit`, `rust_audit` |
| `geiger` | `cargo-geiger`, `rust_geiger` |
| `llvm-cov` | `llvm_cov`, `cargo-llvm-cov`, `rust_llvm_cov`, `cov`, `coverage` |
| `careful` | `cargo-careful`, `rust_careful` |
| `mutants` | `cargo-mutants`, `rust_mutants` |
| `anneal` | `cargo-anneal`, `rust_anneal` |
| `hakari` | `cargo-hakari`, `cargo_hakari`, `rust_hakari` |
| `vet` | `cargo-vet`, `rust_vet` |
| `rust-anything` | `rust_anything` |
| `fast-anything` | `fast_anything` |
| `all` | Expands to all 10 canonical checks above |

---

## 3. Declarative `[[custom_rules]]` Schema (`RawCustomRule`)

`crates/core-contract/src/custom_rule.rs` parses `[[custom_rules]]` tables with `#[serde(deny_unknown_fields)]`. Every custom rule runs during `D0` static scanning on **production, non-manifest files** (`FileScope::Production && !is_manifest`), skipping line comments (`//` and `#`) and Rust `#[cfg(test)]` / `#[cfg(all(test, ...))]` blocks.

| Field | Required | Type | Constraints / Default | Description |
|---|---|---|---|---|
| `id` | Yes | `String` | Length `>= 4`; only uppercase ASCII letters (`A-Z`), digits (`0-9`), and `_` | Rule ID emitted in findings (e.g. `PROJ_NO_RAW_SQL`). Tip: prefix with `CUSTOM_` or `PROJ_` so `classify_tool` classifies `--tool custom-rule`. |
| `lang` | No | `String` | `"rust"`, `"go"`, `"typescript"` (`"ts"`), or `"agnostic"` (`"core"`); omit for all languages | Restricts which file language the rule inspects. |
| `severity` | No | `String` | `"warning"` / `"warn"` (default) or `"error"` | Severity assigned to matching findings. |
| `forbid` | Conditional | `String` | Non-empty substring (required unless `forbid_any` is non-empty) | Exact substring matched against trimmed production lines. |
| `forbid_any` | Conditional | `Vec<String>` | Each entry must be non-empty; deduplicated and merged with `forbid` | List of forbidden substrings (triggers if any entry matches). |
| `glob` | No | `String` | Relative path glob | Only files whose workspace-relative path matches `glob` are scanned. |
| `exclude_glob` | No | `String` | Relative path glob | Excludes matching files from this rule. |
| `exclude_globs` | No | `Vec<String>` | Relative path globs (merged with `exclude_glob`) | Multiple exclusion globs for allowlisted modules (e.g. DB layer). |
| `summary` | Yes | `String` | Length `>= 16` characters | Plain-language summary of what failed (`what`). |
| `why` | Yes | `String` | Length `>= 16` characters | Explanation of the real bug, security risk, or architectural invariant. |
| `fix` | Yes | `String` | Length `>= 16` characters | Concrete remediation instruction. |

### `[[custom_rules]]` Example

```toml
[[custom_rules]]
id = "PROJ_NO_RAW_SQL"
lang = "rust"
severity = "error"
forbid_any = ["sqlx::query(", "sqlx::raw_sql("]
glob = "crates/api/**/*.rs"
exclude_globs = ["crates/api/src/db/**", "crates/api/src/migrations/**"]
summary = "Direct raw SQL construction is forbidden outside the repository DB layer."
why = "Ad-hoc SQL strings bypass typed query builders and central tenant-scoping guards."
fix = "Move the query into crates/api/src/db/ and expose a typed repository method."
```

---

## 4. Environment Variable Reference

`unsloppy` reads `UNSLOPPY_*` variables first and falls back to legacy `DESLOP_*` equivalents via `env_var_with_legacy` and `env_flag_with_legacy`. Boolean variables accept `true`/`1`/`yes`/`on` and `false`/`0`/`no`/`off` (case-insensitive).

### Layered Config Override Variables

| Variable | Legacy Fallback | Format / Values | Overrides Config Key |
|---|---|---|---|
| `UNSLOPPY_CONFIG` | `DESLOP_CONFIG` | File path | Project config file path discovery |
| `UNSLOPPY_LANGUAGES` | `DESLOP_LANGUAGES` | CSV (`rust,go,typescript`) | `languages` |
| `UNSLOPPY_MAX_PROD_FILE_LINES` | `DESLOP_MAX_PROD_FILE_LINES` | Positive integer (`>= 1`) | `max_prod_file_lines` |
| `UNSLOPPY_EXCLUDE_DIRS` | `DESLOP_EXCLUDE_DIRS` | CSV (`fixtures,vendor`) | `exclude_dirs` |
| `UNSLOPPY_DISABLED_RULES` | `DESLOP_DISABLED_RULES` | CSV (`RULE_A,RULE_B`) | `disabled_rules` |
| `UNSLOPPY_RUST_ALL_FEATURES` | `DESLOP_RUST_ALL_FEATURES` | Boolean (`true`/`1`/`yes`/`on` or `false`/`0`/`no`/`off`) | `rust_all_features` |
| `UNSLOPPY_RUST_NO_DEFAULT_FEATURES` | `DESLOP_RUST_NO_DEFAULT_FEATURES` | Boolean | `rust_no_default_features` |
| `UNSLOPPY_RUST_FEATURES` | `DESLOP_RUST_FEATURES` | CSV (`serde,tokio`) | `rust_features` |
| `UNSLOPPY_RUST_TARGET` | `DESLOP_RUST_TARGET` | Target triple (`x86_64-unknown-linux-gnu`) | `rust_target` |
| `UNSLOPPY_RUST_DEEP_CHECKS` | `DESLOP_RUST_DEEP_CHECKS` | CSV (`audit,geiger,llvm-cov`) | `rust_deep_checks` |
| `UNSLOPPY_RUST_MIN_COVERAGE_LINES` | `DESLOP_RUST_MIN_COVERAGE_LINES` | Integer `1..=100` | `rust_min_coverage_lines` |

### Runtime, CLI, Gate & Installer Variables

| Variable | Legacy Fallback | Values / Default | Effect |
|---|---|---|---|
| `UNSLOPPY_GATE_TIMEOUT_SECS` | `DESLOP_GATE_TIMEOUT_SECS` | Positive integer (default `600`) | Per-step timeout in seconds for `unsloppy gate` (overridden by `--timeout <secs>`). |
| `UNSLOPPY_COLOR` | — | `auto`, `always`, `never` | Global default for `--color`. Also respects `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, and `TERM=dumb`. |
| `UNSLOPPY_DEEP_FINDINGS` | `DESLOP_DEEP_FINDINGS` | Presence check (`1`) | Enables live execution of slow/deep Rust companion probes (`cargo-audit`, `cargo-vet`, `cargo-hakari`, `cargo-geiger`, `cargo-anneal`, `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`, `rust-anything`, `fast-anything`) during `unsloppy check` when cached `.unsloppy/*.json` reports are absent. |
| `UNSLOPPY_SKIP_EXTERNAL_FINDINGS` | `DESLOP_SKIP_EXTERNAL_FINDINGS` | Presence check (`1`) | Disables all external companion collectors (`deslopfy`, `deslop-please`, `tokensave`, `anti-slop`, deep Rust tools) during `unsloppy check` for pure built-in scanning. |
| `UNSLOPPY_DISABLE_MBX` | `DESLOP_DISABLE_MBX` | Presence check (`1`) | Bypasses `mbx` (`mr-boxington`) and invokes plain `cargo` directly in Rust build-gate steps. |
| `UNSLOPPY_REPO` | — | `owner/repo` (default `MustCodeAl/unsloppy`) | GitHub repository slug used by `scripts/install.sh`. |
| `UNSLOPPY_INSTALL_DIR` | — | Directory path (default `~/.local/bin`) | Destination binary directory for `scripts/install.sh`. |
| `UNSLOPPY_VERSION` | — | `latest` or release tag (e.g. `v0.6.0`) | Release version installed by `scripts/install.sh`. |
| `UNSLOPPY_METHOD` | — | `auto`, `mise`, or fallback to archive/cargo | Installer strategy selection in `scripts/install.sh`. |

---

## 5. Inspecting Resolved Config (`unsloppy config`)

`unsloppy config` loads all 6 layers for `--cwd` (default `.`) and displays active sources from lowest to highest precedence alongside resolved values:

```bash
# Human summary
unsloppy config

# Inspect a different repository
unsloppy config --cwd ../my-service

# Machine-readable JSON (`sources` array + `resolved` object)
unsloppy config --json
```

The JSON output emits:
- `sources`: ordered array of active sources (e.g. `"global: /Users/.../.config/unsloppy/config.toml"`, `"mise: mise.toml"`, `"project: unsloppy.toml"`, `"local: unsloppy.local.toml"`, `"env: UNSLOPPY_*"`)
- `resolved`: `languages`, `max_prod_file_lines`, `layer_order`, `crate_order`, `ts_layer_order`, `ts_tla_specs`, `exclude_dirs`, `disabled_rules`, `rust_target`, `rust_deep_checks`, `rust_min_coverage_lines`, and `custom_rules_count`.

---

## 6. Real-World Configuration Examples

### Rust Multi-Crate Workspace (`unsloppy.toml`)

```toml
languages = ["rust"]
max_prod_file_lines = 600
layer_order = ["core", "pack", "ai", "mcp", "cli"]
crate_order = [
  "core-contract",
  "core-io",
  "core-ratchet",
  "core-receipt",
  "core-scanner",
  "core-runner",
  "pack-rust",
  "cli-app",
]
exclude_dirs = ["tests/fixtures", "benches/corpus"]
disabled_rules = ["RUST_PUBLIC_STRING_ERROR"]
rust_all_features = true
rust_deep_checks = ["audit", "geiger", "llvm-cov"]
rust_min_coverage_lines = 80
```

### Go Monorepo (`unsloppy.toml`)

```toml
languages = ["go"]
max_prod_file_lines = 500
exclude_dirs = ["vendor", "third_party", "api/generated"]

[max_prod_file_lines_by_lang]
go = 450

[[custom_rules]]
id = "PROJ_NO_GLOBAL_HTTP_DEFAULT"
lang = "go"
severity = "error"
forbid_any = ["http.DefaultClient", "http.Get(", "http.Post("]
exclude_globs = ["cmd/devtool/**"]
summary = "Direct use of net/http default client lacks request timeouts."
why = "http.DefaultClient has no timeout and can hang worker goroutines indefinitely."
fix = "Inject a configured *http.Client with an explicit Timeout and context."
```

### TypeScript / Next.js + Rust/Go Full-Stack App (`unsloppy.toml`)

```toml
languages = ["rust", "typescript", "wire"]
max_prod_file_lines = 700
ts_layer_order = ["domain", "services", "hooks", "components", "app"]
ts_tla_specs = ["specs/checkout.tla.ts"]
wire_dto_types = ["OrderEvent", "CartSnapshot"]
wire_client_dirs = ["web/src/api", "web/src/trpc"]
exclude_dirs = [".next", "playwright-report"]

[max_prod_file_lines_by_lang]
typescript = 450
rust = 700
```

### `mise.toml` Integration (`[settings.unsloppy]` & `[env]`)

`unsloppy` natively reads both `[settings.unsloppy]` (structured TOML keys) and `[env]` (`UNSLOPPY_*` strings/integers/booleans) directly from `mise.toml`, `.mise.toml`, and `mise.local.toml`:

```toml
[settings.unsloppy]
languages = ["rust", "typescript"]
max_prod_file_lines = 600
exclude_dirs = ["tests/fixtures"]
rust_deep_checks = ["audit"]

[env]
UNSLOPPY_GATE_TIMEOUT_SECS = "900"
UNSLOPPY_COLOR = "auto"

[tasks.verify]
description = "Run strict static check and post-build gate"
run = [
  "unsloppy check --changed --strict",
  "unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json",
]
```
