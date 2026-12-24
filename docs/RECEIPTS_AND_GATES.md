# Verification Receipts, Gates & Waiver Governance

`unsloppy` enforces **honest verification**: every `unsloppy gate` run produces a tamper-evident receipt recording exactly which checks ran, which tools were missing (`DEGRADED`), which steps were bypassed (`--skip` or `--only`), whether the git working tree was dirty, and what waivers or `unsafe`/FFI escape hatches exist in production code.

---

## 1. Gate Phases & Lifecycle Shortcuts

`unsloppy gate --phase <PHASE>` runs staged deterministic checks (`D0`, `D1`, and `D2`). Three top-level lifecycle shortcuts delegate to the same engines:

| Phase / Shortcut | Equivalent `gate` Call | Layers Executed | Receipt Default |
|---|---|---|---|
| `pre-commit` (`unsloppy pre-commit`) | `unsloppy check` (for `pre-commit` shortcut) or `gate --phase pre-commit` | `D0` static checks only (`static_audit`) | None unless `--receipt` passed |
| `post-build` (`unsloppy post-build`) | `unsloppy gate --phase post-build` | `D0` (`static_audit`) + `D1` build/lint/test/doc/dependency steps | None unless `--receipt` passed |
| `pre-pr` (`unsloppy pre-pr`) | `unsloppy gate --phase pre-pr` | `D0` + `D1` + `D2` formal/security/audit/supply-chain/workflow steps | `unsloppy pre-pr` defaults `--receipt` to `.unsloppy/receipt.json` |

---

## 2. Complete Gate Step ID Reference

When a repository contains nested sub-projects (e.g., nested Cargo workspaces, Go modules, or `tsconfig.json` packages), step names are qualified as `<step_id>(<sub_prefix>)`. Passing either the bare `<step_id>` or the qualified `<step_id>(<sub_prefix>)` to `--skip` or `--only` matches the step.

### Core & Cross-Language Steps

| Step ID | Layer | Phase | Command / Condition |
|---|---|---|---|
| `static_audit` | `D0-static` | All | Built-in `run_check` (`core-scanner`, enabled `pack-*`, companions). Fails if `errors > 0`. |
| `gha_zizmor` | `D1-build` | `pre-pr` | Runs `zizmor --offline .github/workflows` if `.github/workflows/*.{yml,yaml}` exists; `degraded` if `zizmor` is missing. |
| `rust_anything` | `D2-runtime` | `pre-pr` (auto) or `--with rust-anything` | Runs `rust-anything obligations . --check` when `.rust-anything` or `rust-anything.toml` exists or `--with rust-anything` is set. |
| `fast_anything` | `D2-runtime` | `pre-pr` (auto) or `--with fast-anything` | Runs `fast-anything check` when `.fast-anything` or `fast-anything.json` exists or `--with fast-anything` is set. |

### Rust Steps (`crates/pack-rust/src/build_gate/mod.rs` & `extra_tools.rs`)

Standard Rust `D1` steps run in `post-build` and `pre-pr`:

| Step ID | Layer | Command / Driver | Notes |
|---|---|---|---|
| `rust_fmt` | `D1-build` | `cargo fmt --all -- --check` | Formatting verification. |
| `rust_clippy` | `D1-build` | `mbx` (or `cargo`) `clippy --workspace --all-targets [features] -- -D warnings` | Uses `mbx` (`mr-boxington`) automatically unless `RUSTC_WRAPPER` or `UNSLOPPY_DISABLE_MBX` is set. |
| `rust_test` | `D1-build` | Prefers `cargo nextest run --workspace --no-tests=warn` + `cargo test --workspace --doc`; falls back to `cargo test --workspace` | Extracts `passed` and `ignored` test counts into `receipt.tests`. |
| `rust_doc` | `D1-build` | `cargo doc --workspace --no-deps [features]` with `RUSTDOCFLAGS="-D warnings"` | Catches broken intra-doc links and missing docs warnings. |
| `rust_deny` | `D1-build` | `cargo deny [--config <path>] check` | Searches up to 4 parent directories for `deny.toml`; `degraded` if `deny.toml` or `cargo-deny` is missing. |
| `rust_machete` | `D1-build` | Prefers `cargo shear`; falls back to `cargo-machete .` | Unused dependency detection; `degraded` if neither is installed. |
| `rust_deslop_please` | `D1-build` | `deslop-please --json --lang rust [features] [--target] [--ignore ...] [--allow .deslop-please.allow]` | Requires `deslop-please >= 0.3.0`; `degraded` if missing or older. |
| `rust_deslopfy` | `D1-build` | `cargo-deslopfy deslopfy` (or `cargo deslopfy`) | Requires `cargo-deslopfy >= v0.5.0`; `degraded` if missing or older. |

Deep & `pre-pr` Rust steps (triggered automatically in `pre-pr` when target markers exist, or explicitly via `--with` / `rust_deep_checks`):

| Step ID | Layer | Trigger Condition | Command |
|---|---|---|---|
| `rust_kani` | `D2-runtime` | `pre-pr` + `#[kani::proof]` found in Rust sources | `cargo kani --workspace` |
| `rust_semver_checks` | `D1-build` | `pre-pr` + publishable `src/lib.rs` (without `publish = false`) + `v*` git tags | `cargo semver-checks check-release` |
| `rust_audit` | `D1-build` | (`pre-pr` + `Cargo.lock`) or `--with audit` | `cargo audit` |
| `rust_geiger` | `D1-build` | `--with geiger` (or `rust_deep_checks`) | `cargo geiger --all-targets [features]` |
| `rust_llvm_cov` | `D2-runtime` | `--with llvm-cov` or (`pre-pr` + `rust_min_coverage_lines`) | `cargo llvm-cov --workspace --summary-only [features] [--fail-under-lines N]` |
| `rust_careful` | `D2-runtime` | `--with careful` | `cargo careful test --workspace [features]` |
| `rust_mutants` | `D2-runtime` | `--with mutants` | `cargo mutants --workspace --no-times [features]` |
| `rust_hakari` | `D1-build` | (`pre-pr` + `.config/hakari.toml`) or `--with hakari` | `cargo hakari verify` |
| `rust_vet` | `D1-build` | (`pre-pr` + `supply-chain/config.toml`) or `--with vet` | `cargo vet --locked` |
| `rust_anneal` | `D2-runtime` | (`pre-pr` + `anneal.toml`) or `--with anneal` | `cargo anneal verify` |

### Go Steps (`crates/pack-go/src/build_gate.rs`)

| Step ID | Layer | Phase / Trigger | Command |
|---|---|---|---|
| `go_fmt` | `D1-build` | `post-build`, `pre-pr` | `gofmt -l .` (fails if stdout is non-empty) |
| `go_vet` | `D1-build` | `post-build`, `pre-pr` | `go vet ./...` |
| `go_mygo_vet` | `D1-build` | `post-build`, `pre-pr` (only when `go.mod` contains `github.com/egoist/mygo/cmd/mygo`) | `go tool mygo vet .` |
| `go_mobile_tags` | `D1-build` | `post-build`, `pre-pr` (only when `//go:build` mentions `ios` or `android`) | `go test -tags ios -run ^$ ./...` |
| `go_test_race` | `D1-build` | `post-build`, `pre-pr` | `go test -race -shuffle=on -count=1 ./...` |
| `go_golangci_lint` | `D1-build` | `post-build`, `pre-pr` | `golangci-lint run` |
| `go_deadcode` | `D1-build` | `post-build`, `pre-pr` | `deadcode -test ./...` |
| `go_arch_lint` | `D1-build` | `post-build`, `pre-pr` (`degraded` if `.go-arch-lint.yml` or `go-arch-lint` missing) | `go-arch-lint check` |
| `go_govulncheck` | `D1-build` | `post-build`, `pre-pr` | `govulncheck ./...` |
| `go_deslop_please` | `D1-build` | `post-build`, `pre-pr` | `deslop-please --json --lang go ...` |
| `go_nilaway` | `D2-runtime` | `pre-pr` | `nilaway ./...` |
| `go_capslock` | `D1-build` | `pre-pr` | `capslock -packages=./...` |

### TypeScript Steps (`crates/pack-ts/src/build_gate.rs`)

| Step ID | Layer | Phase / Trigger | Command |
|---|---|---|---|
| `ts_typecheck` | `D1-build` | `post-build`, `pre-pr` | `tsc --noEmit` (global `tsc` or `./node_modules/.bin/tsc`) |
| `ts_lint` | `D1-build` | `post-build`, `pre-pr` | Auto-selects first installed of: `oxlint .`, `biome check .`, `eslint .` |
| `ts_knip` | `D1-build` | `post-build`, `pre-pr` | `knip` (cleanly skipped if sub-directory tsconfig has no `package.json`) |
| `ts_deslop_please` | `D1-build` | `post-build`, `pre-pr` | `deslop-please --json --lang typescript ...` |
| `ts_tla` | `D2-runtime` | `pre-pr` (when `*.tla.{ts,tsx,mts,js,mjs}`, `*.tla`+`.cfg`, or `ts_tla_specs` exist) | `tla` (`tla-ts`) model verification; fails if configured `ts_tla_specs` path is missing or invalid |

---

## 3. Gate Flags, Summary & Exit Codes

### `unsloppy gate` Flags

| Flag | Default | Effect |
|---|---|---|
| `--cwd <DIR>` | `.` | Target repository directory |
| `--phase <PHASE>` | `post-build` | `pre-commit`, `post-build`, or `pre-pr` (`precommit`/`postbuild`/`prepr` aliases) |
| `--lang <LANG>` | _(auto)_ | Filter to one pack (`rust`, `go`, `typescript`/`ts`, `wire`) |
| `--skip <STEPS>` | `[]` | Comma-separated step IDs to skip (marks receipt `TAINTED`) |
| `--only <STEPS>` | `[]` | Comma-separated step IDs to run exclusively (records `--only:<steps>` in `skipped_steps` unless `--skip` is also set; marks receipt `TAINTED`) |
| `--with <TOOLS>` | `[]` | Comma-separated deep tools (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `anneal`, `hakari`, `vet`, `rust-anything`, `fast-anything`, `all`) |
| `--fail-fast` | `false` | Stop running later steps immediately after the first `Fail` step |
| `--timeout <SECS>` | `600` | Per-step timeout in seconds (precedence: `--timeout` > `UNSLOPPY_GATE_TIMEOUT_SECS` > `DESLOP_GATE_TIMEOUT_SECS` > `600`) |
| `--strict` | `false` | Exit `2` on degraded optional steps (`Status::Degraded`) or static warnings (`check.summary.warnings > 0`) |
| `--require-untainted` | `false` | Exit `2` whenever `receipt.tainted` is `true` (on `post-build` / `pre-pr` shortcuts, flag is `--fail-on-taint`) |
| `--receipt [<PATH>]` | `None` | Write receipt JSON atomically; bare `--receipt` defaults to `.unsloppy/receipt.json` |
| `--json` | `false` | Emit `VerificationReceipt` JSON to stdout instead of the human gate summary |

### Gate Summary & Exit Codes

Human gate output (`render_gate_human`) prints each step badge (`[PASS    ]`, `[FAIL    ]`, `[DEGRADED]`), duration, summary, up to 25 tail diagnostic lines on failure, an aggregate **Gate Summary** line:

```text
  Gate Summary : 8 passed · 0 degraded · 0 failed · 4210 ms total
```

followed by the **Receipt Verdict** (`CLEAN (UNTAINTED ...)`, `TAINTED (...)`, `FAILED`, or `FAILED (and TAINTED ...)`).

| Exit Code | Condition |
|---:|---|
| `0` | `receipt.status` is `pass` (or `degraded` without `--strict`), zero warnings if `--strict`, and untainted if `--require-untainted` (`--fail-on-taint`). |
| `1` | Invalid CLI flags, invalid config, or receipt read/write I/O error. |
| `2` | `receipt.status == Fail`, or `--strict` with `Degraded` / `warnings > 0`, or `--require-untainted` (`--fail-on-taint`) with `receipt.tainted == true`. |

---

## 4. `.unsloppy/receipt.json` Schema & Taint Triggers

### JSON Schema (`VerificationReceipt`, `schema_version = 1`)

```json
{
  "schema_version": 1,
  "generated_at": "2026-12-24T01:55:00Z",
  "git_head": "a1b2c3d4e5f6...",
  "git_dirty": false,
  "toolchain_versions": { "rustc": "rustc 1.100.0", "cargo": "cargo 1.100.0" },
  "lockfile_hashes": { "Cargo.lock": "0123456789abcdef" },
  "status": "pass",
  "tainted": false,
  "taint_reasons": [],
  "verified_steps": ["static_audit", "rust_fmt", "rust_clippy", "rust_test"],
  "failed_steps": [],
  "degraded_steps": [],
  "skipped_steps": [],
  "assumptions": {
    "waived_count": 0,
    "expired_waivers": 0,
    "allow_attributes": 0,
    "unsafe_blocks": 0,
    "ffi_externs": 0,
    "inline_asm": 0,
    "capabilities": { "exec": 2 },
    "project_waivers": []
  },
  "audit": {
    "files_scanned": 42,
    "errors": 0,
    "warnings": 0,
    "waived_count": 0,
    "stale_waivers": 0,
    "score": 100,
    "duration_ms": 95
  },
  "tests": {
    "passed": 128,
    "ignored": 0
  }
}
```

### Every Condition That Marks `tainted: true`

`collect_taint_reasons` in `crates/core-receipt/src/builder.rs` sets `tainted = true` and appends a human-readable entry to `taint_reasons` whenever **any** of these 8 conditions hold:

1. **Skipped steps**: `skipped_steps` is non-empty (`--skip` or `--only`).
2. **Degraded steps**: `degraded_steps` is non-empty (missing optional tool or missing config such as `deny.toml` / `.go-arch-lint.yml`).
3. **Active waivers**: `assumptions.waived_count > 0` (project waivers in `.unsloppy/waivers.json` or inline `deslop:allow` comments).
4. **Expired waivers**: `assumptions.expired_waivers > 0`.
5. **Dirty working tree**: `git_dirty == true` (uncommitted tracked or untracked changes).
6. **Production `unsafe` blocks**: `assumptions.unsafe_blocks > 0`.
7. **Production `extern` FFI boundaries**: `assumptions.ffi_externs > 0`.
8. **Production inline assembly**: `assumptions.inline_asm > 0`.

Note: `lockfile_hashes` records FNV-1a-64 hashes of repository lockfiles (`Cargo.lock`, `go.sum`, etc.). `assumptions.capabilities` is omitted from JSON when empty and tracks static production capability surface counts (`exec`, `network`, `ffi_cgo`, `dynamic_eval`).

---

## 5. Receipt Inspection & Regression Diffing (`unsloppy inspect`)

### Inspect a Single Receipt

```bash
# Reads .unsloppy/receipt.json (with automatic read fallback to .deslop/receipt.json)
unsloppy inspect
unsloppy inspect path/to/receipt.json
unsloppy inspect --json
```

### Diff Base vs. Head Receipts (`--diff`)

```bash
unsloppy inspect --diff base-receipt.json head-receipt.json
unsloppy inspect --diff base-receipt.json head-receipt.json --json
```

`diff_receipts` in `crates/core-receipt/src/diff/mod.rs` exits `2` (`regressed: true`) if **any** of the following regressions are detected:

| Regression Check | Trigger Condition |
|---|---|
| Failing gate step | `!head.failed_steps.is_empty()` |
| Taint regression | `!base.tainted && head.tainted` (clean → tainted) |
| Active waiver creep | `head.assumptions.waived_count > base.assumptions.waived_count` |
| Expired waiver creep | `head.assumptions.expired_waivers > base.assumptions.expired_waivers` |
| `#[allow]` creep | `head.assumptions.allow_attributes > base.assumptions.allow_attributes` |
| `unsafe` creep | `head.assumptions.unsafe_blocks > base.assumptions.unsafe_blocks` |
| FFI `extern` creep | `head.assumptions.ffi_externs > base.assumptions.ffi_externs` |
| Inline assembly creep | `head.assumptions.inline_asm > base.assumptions.inline_asm` |
| Skipped step creep | `head.skipped_steps.len() > base.skipped_steps.len()` |
| Degraded step creep | `head.degraded_steps.len() > base.degraded_steps.len()` |
| Static error creep | `head.audit.errors > base.audit.errors` |
| Static warning creep | `head.audit.warnings > base.audit.warnings` |
| **Test count shrinkage** | `head.tests.passed < base.tests.passed` |
| **`#[ignore]` creep** | `head.tests.ignored > base.tests.ignored` |
| **Capability creep** | Any runtime capability (`exec`, `network`, `ffi_cgo`, `dynamic_eval`) present (`> 0`) in `head.assumptions.capabilities` that was `0` or absent in `base` |

`--json` emits `ReceiptDiff` containing `regressed`, `base_git_head`, `head_git_head`, `base_tainted`, `head_tainted`, all 12 signed `*_delta` integer fields (`head - base`), `added_capabilities`, and `regression_reasons`.

---

## 6. Human-Only Waiver & Debt-Ratchet Governance

AI agents should fix findings rather than silencing them; waivers exist for **human-reviewed** invariants and automatically mark verification receipts `TAINTED` until resolved.

### Recording & Auditing Waivers

```bash
# Record a repo-wide or file-scoped waiver in .unsloppy/waivers.json
unsloppy waive RUST_CLONE_DENSITY \
  --reason "Backtrack parser snapshots immutable token slice before arena cutover" \
  --file crates/parser/src/cursor.rs \
  --expires 2027-03-31

# List active and expired waivers
unsloppy waivers list
unsloppy waivers list --json

# Fail (exit 2) if any waiver in .unsloppy/waivers.json has expired
unsloppy waivers check
```

- `unsloppy waive` verifies that the rule ID exists in `CORE_RULES` or a language pack (`Unknown rule` exits `1`).
- Writes to `.unsloppy/waivers.json` atomically (or updates `.deslop/waivers.json` if that legacy file already exists and `.unsloppy/waivers.json` does not).
- Inline waivers are also supported as single-line comments (`// deslop:allow <RULE_ID> reason="..."`) suppressing findings on the same line or immediately following line (`iw.line == finding.line || iw.line + 1 == finding.line`).

### Reason Validation Rules (`crates/core-ratchet/src/reason.rs`)

Both `unsloppy waive` and inline waivers enforce `validate_reason` (failing validation emits `CORE_TRIVIAL_WAIVER` at `ERROR` severity):

1. **Minimum length**: At least **12 characters** after trimming outer whitespace, `"`, `'`, `.`, and `!`.
2. **Banned exact strings** (case-insensitive): `ok`, `safe`, `fix`, `todo`, `later`, `temp`, `tmp`, `ignore`, `none`, `wip`, `hack`, `skip`, `na`, `n/a`, `trust me`, `works`, `needed`, `fine`, `test`, `legacy`.
3. **Banned prefixes**: `todo:`, `fixme:`.
4. **Banned substrings**: `temporary workaround`, `placeholder`, `document reason`, `fix later`, `remove later`, `will fix`.

### Expiry & Staleness Enforcement (`crates/core-ratchet/src/waiver.rs`)

- **Strict date format**: `--expires` / `expires_on` must be a valid calendar `YYYY-MM-DD` date (leap years and month lengths validated by `check_expiry`; invalid dates emit `CORE_INVALID_WAIVER_FILE`).
- **Expired waivers** (`today_ymd > expires_on`): Stop suppressing findings, increment `expired_waivers` (tainting receipts), emit `CORE_EXPIRED_WAIVER` (`ERROR`), and cause `unsloppy waivers check` to exit `2`.
- **Stale waivers**: Active waivers targeting a missing file or matching `0` findings emit `CORE_STALE_WAIVER` (`WARNING`) so unused exceptions are cleaned up promptly.
- **Debt Ratchet (`.unsloppy/baseline.json`)**: If `.unsloppy/baseline.json` (or legacy `.deslop/baseline.json`) is present, `run_check` enforces that per-rule/per-file finding counts never exceed the recorded baseline; any increase emits `CORE_RATCHET_REGRESSION` (`ERROR`).
