# Programmatic Rust Library API (`unsloppy`)

The `unsloppy` workspace crate (`crates/unsloppy`, package name `unsloppy`) exposes static analysis, staged verification gates, layered configuration loading, workspace Dependency Structure Matrix (DSM) checks, `Cargo.lock` dependency audits, `cargo build --timings` parsing, offline crate-context generation, hook installation, planted-defect selftests, and AI harness drift checks directly in Rust without spawning the `unsloppy` CLI subprocess.

Use it inside `xtask` runners, integration tests, custom build tools, or internal developer CLIs.

---

## 1. Add the Dependency

`unsloppy` targets Rust **1.100+** (`edition = "2024"`) and can be consumed as a Git dependency pinned to a release tag (or path dependency inside a workspace):

```toml
[dependencies]
unsloppy = { git = "https://github.com/MustCodeAl/unsloppy.git", tag = "v0.7.0" }
```

---

## 2. Quickstart

```rust
use unsloppy::{CheckRequest, GateRequest, Unsloppy, UnsloppyError};

fn verify_workspace() -> Result<(), UnsloppyError> {
    let client = Unsloppy::new(".");

    // Run sub-second D0 static checks on uncommitted files
    let check = client.check(CheckRequest::changed().strict())?;
    if !check.is_clean() {
        eprintln!("{}", check.render_human());
    }

    // Run the post-build verification gate (D0 + D1) and write a receipt
    let gate = client.gate(GateRequest::post_build().receipt(".unsloppy/receipt.json"))?;
    println!("Gate status: {}, tainted: {}", gate.receipt.status.as_str(), gate.receipt.tainted);

    Ok(())
}
```

---

## 3. `Unsloppy` Client Methods

Bind a client to a repository root with `Unsloppy::new(root)`.

| Method | Exact Signature | Behavior |
|---|---|---|
| `Unsloppy::new` | `pub fn new(root: impl Into<PathBuf>) -> Self` | Creates a client targeting `root`. |
| `root` | `pub fn root(&self) -> &Path` | Returns the configured repository root path. |
| `Unsloppy::packs` | `pub fn packs() -> &'static [&'static dyn LanguagePack]` | Returns all built-in language packs (`RustPack`, `GoPack`, `TypeScriptPack`, `WirePack`). |
| `Unsloppy::rules` | `pub fn rules() -> Vec<&'static RuleSpec>` | Returns every registered deterministic D0 rule specification (`CORE_RULES` plus all packs, 98 total). |
| `config` | `pub fn config(&self) -> Result<(RepoConfig, Vec<String>), UnsloppyError>` | Loads layered configuration (`defaults < global < mise < project < local < env`) alongside ordered active source labels. |
| `doctor` | `pub fn doctor(&self) -> Vec<DoctorCheck>` | Probes the local system toolchain (`probe_system_tool`), companion integrations, `mbx`/worktrees, and `RUSTC_WRAPPER` conflicts. |
| `init` | `pub fn init(&self, mode: ApplyMode) -> Result<Vec<InitAction>, UnsloppyError>` | Previews (`ApplyMode::DryRun`) or atomically writes (`ApplyMode::Apply`) starter `clippy.toml`, `deny.toml`, `unsloppy.toml`, and hooks. |
| `check` | `pub fn check(&self, request: CheckRequest) -> Result<CheckOutcome, UnsloppyError>` | Runs sub-second static D0 checks plus companion findings (`deslop-please`, `cargo-deslopfy`, `tokensave`, `anti-slop`, Rust ecosystem companions). |
| `batch_script` | `pub fn batch_script(&self, request: CheckRequest, options: &BatchScriptOptions) -> Result<GeneratedBatchScript, UnsloppyError>` | Runs static D0 checks and generates a runnable, wave-ordered, atomic batch-fix script (`python`, `node`, `shell`) or file-disjoint swarm `prompt`. |
| `gate` | `pub fn gate(&self, request: GateRequest) -> Result<GateReport, UnsloppyError>` | Runs a staged verification gate (`pre-commit`, `post-build`, or `pre-pr`), returning executed `StepResult`s and a `VerificationReceipt`. |
| `dsm` | `pub fn dsm(&self) -> Result<DsmReport, UnsloppyError>` | Computes the workspace Dependency Structure Matrix (DSM), crate coupling metrics (`Ca`, `Ce`, `instability_milli`), and upper-triangular DAG violations. |
| `deps` | `pub fn deps(&self) -> Result<CargoDepsReport, UnsloppyError>` | Audits `Cargo.lock` for duplicate crate versions, git sources, native OpenSSL/TLS crates, and declared workspace features. |
| `timings` | `pub fn timings(&self, explicit_file: Option<&Path>) -> Result<TimingsReport, UnsloppyError>` | Parses `cargo build --timings` HTML reports (latest under `CARGO_TARGET_DIR/cargo-timings` or explicit path) and marks slow crates with duplicate `Cargo.lock` versions. |
| `crate_context` | `pub fn crate_context(&self) -> Result<CrateContextReport, UnsloppyError>` | Generates offline crate-context guidance (edition, MSRV, workspace policy, direct deps, features, ecosystem cards, Markdown) from `Cargo.toml` and `Cargo.lock`. |
| `selftest` | `pub fn selftest(&self, keep: SelftestKeepMode) -> SelftestReport` | Runs live planted-defect self-verification across all rules and receipt diff probes. |
| `hooks` | `pub fn hooks(&self, provider: HookProvider, mode: HookMode) -> Result<HookInstallReport, UnsloppyError>` | Previews (`HookMode::DryRun`) or installs (`HookMode::Apply`) verification hooks for AI clients and git. |
| `sync_harnesses` | `pub fn sync_harnesses(&self, mode: SyncMode) -> Result<SyncReport, UnsloppyError>` | Generates (`SyncMode::Write`) or drift-checks (`SyncMode::Check`) canonical `ai/` plugin, skill, and agent files. |

---

## 4. Static Checks: `CheckRequest` & `CheckOutcome`

### `CheckRequest` Builder

`CheckRequest` implements `Default` (equivalent to `CheckRequest::full_repo()` with `StrictMode::Standard`, no language filter, `FindingFilter::default()`, and `RenderOptions::default()`).

| Method | Signature | Behavior |
|---|---|---|
| `CheckRequest::full_repo` | `pub fn full_repo() -> Self` | Scans all tracked and unignored files in the workspace (`ScanScope::FullRepo`). |
| `CheckRequest::changed` | `pub fn changed() -> Self` | Scans only uncommitted and untracked git files plus manifests (`ScanScope::ChangedOnly`). |
| `strict` | `pub fn strict(mut self) -> Self` | Sets `StrictMode::Strict` so `CheckOutcome::is_clean()` also requires zero warnings. |
| `lang` | `pub fn lang(mut self, lang: Lang) -> Self` | Restricts scanning to one pack (`Lang::Rust`, `Lang::Go`, `Lang::TypeScript`, `Lang::CrossWire`, or `Lang::Agnostic`). |
| `filter` | `pub fn filter(mut self, filter: FindingFilter) -> Self` | Filters findings post-scan (recomputing `summary.errors` and `summary.warnings`). |
| `render_options` | `pub fn render_options(mut self, render: RenderOptions) -> Self` | Configures `GroupBy`, `Verbosity`, JSON finding `fields`, and top-level JSON `sections`. |

### `CheckOutcome`

| Member / Method | Signature | Behavior |
|---|---|---|
| `report` | `pub report: CheckReport` | Contains `findings: Vec<Finding>`, `summary: AuditSummary`, and `assumptions: CodeAssumptions`. |
| `is_clean` | `pub fn is_clean(&self) -> bool` | Returns `true` when `report.summary.errors == 0` (and `report.summary.warnings == 0` when `.strict()` was set). |
| `render` | `pub fn render(&self, format: OutputFormat) -> String` | Renders findings in `OutputFormat::Human`, `Json`, `Jsonl`, `Markdown`, `Tsv`, `Compact`, `Sarif`, or `Github`. |
| `render_human` | `pub fn render_human(&self) -> String` | Shorthand for `self.render(OutputFormat::Human)` with the 10-cell score meter and inline snippets on blocking errors. |
| `generate_batch_script` | `pub fn generate_batch_script(&self, options: &BatchScriptOptions) -> GeneratedBatchScript` | Generates a wave-ordered, bottom-up batch-fix script or swarm prompt with safe mechanical auto-transforms and dry-run unified diff previews. |

---

## 5. Verification Gates: `GateRequest` & `GateReport`

### `GateRequest` Builder

| Method | Signature | Behavior |
|---|---|---|
| `GateRequest::new` | `pub fn new(phase: Phase) -> Self` | Creates a gate request for `Phase::Init`, `Phase::PreCommit`, `Phase::PostBuild`, or `Phase::PrePr`. |
| `GateRequest::pre_commit` | `pub fn pre_commit() -> Self` | Fast static `Phase::PreCommit` gate (`D0`). |
| `GateRequest::post_build` | `pub fn post_build() -> Self` | Default `Phase::PostBuild` gate (`D0` + `D1`). |
| `GateRequest::pre_pr` | `pub fn pre_pr() -> Self` | Full `Phase::PrePr` gate (`D0` + `D1` + target-triggered `D2` such as `rust_kani` and `ts_tla`). |
| `strict` | `pub fn strict(mut self) -> Self` | Marks strict policy intent on the `GateRequest` builder (inspect `report.receipt.status` / `report.receipt.audit.warnings` / `report.receipt.tainted` to fail on warnings or `Status::Degraded`). |
| `fail_fast` | `pub fn fail_fast(mut self) -> Self` | Sets `FailFastMode::StopOnFailure` to stop running later steps after the first failure. |
| `lang` | `pub fn lang(mut self, lang: Lang) -> Self` | Restricts execution to one `Lang` pack. |
| `receipt` | `pub fn receipt(mut self, path: impl Into<String>) -> Self` | Writes `VerificationReceipt` JSON atomically to `path` (e.g. `".unsloppy/receipt.json"`). |
| `with_tools` | `pub fn with_tools<I, S>(mut self, tools: I) -> Self` | Enables extra deep Rust steps (`"audit"`, `"geiger"`, `"llvm-cov"`, `"careful"`, `"mutants"`, `"anneal"`, `"hakari"`, `"vet"`, `"rust-anything"`, `"fast-anything"`, `"all"`). |
| `skip_steps` | `pub fn skip_steps<I, S>(mut self, steps: I) -> Self` | Skips named steps (always taints the emitted receipt). |
| `only_steps` | `pub fn only_steps<I, S>(mut self, steps: I) -> Self` | Runs only named steps (always taints the emitted receipt). |
| `timeout_secs` | `pub fn timeout_secs(mut self, secs: u64) -> Self` | Overrides the per-step command timeout in seconds for this gate call (reset automatically upon completion). |

### `GateReport` & `diff_receipts`

`GateReport` exposes:
- `check: CheckReport` — Static D0 findings, `AuditSummary`, and `CodeAssumptions`.
- `steps: Vec<StepResult>` — Step `name`, `layer`, `status` (`Pass`, `Fail`, `Degraded`), `duration_ms`, `summary`, `details`, and optional `test_counts: Option<TestCounts>`.
- `receipt: VerificationReceipt` — Tamper-evident receipt containing `schema_version`, `generated_at`, `git_head`, `git_dirty`, `toolchain_versions`, `lockfile_hashes`, `status`, `tainted`, `taint_reasons`, `verified_steps`, `failed_steps`, `degraded_steps`, `skipped_steps`, `assumptions`, `audit`, and `tests`.

Compare two receipts programmatically with `diff_receipts(base: &VerificationReceipt, head: &VerificationReceipt) -> ReceiptDiff`:
- `ReceiptDiff::regressed: bool`
- Signed deltas (`i64`): `waived_delta`, `expired_waivers_delta`, `allow_attributes_delta`, `unsafe_blocks_delta`, `ffi_externs_delta`, `inline_asm_delta`, `skipped_steps_delta`, `degraded_steps_delta`, `errors_delta`, `warnings_delta`, `tests_passed_delta`, `tests_ignored_delta`
- `added_capabilities: Vec<String>` (`exec`, `network`, `ffi_cgo`, `dynamic_eval`)
- `regression_reasons: Vec<String>`

---

## 6. Error Handling: `UnsloppyError`

All fallible methods on `Unsloppy` return `Result<T, UnsloppyError>`. `UnsloppyError` derives `Debug` and `thiserror::Error`:

| Variant | Returned By | Cause |
|---|---|---|
| `UnsloppyError::Config(String)` | `config()`, `dsm()` | Malformed config file (`unsloppy.toml`, `mise.toml`, local override) or invalid env override. |
| `UnsloppyError::Check(String)` | `check()` | Configuration loading or static scanning failure. |
| `UnsloppyError::Gate(String)` | `gate()` | Configuration loading, step orchestration, or receipt persistence failure. |
| `UnsloppyError::Init(String)` | `init()` | Creating starter guardrails or hooks failed. |
| `UnsloppyError::Deps(String)` | `deps()` | `Cargo.lock` is missing or unreadable. |
| `UnsloppyError::Timings(String)` | `timings()` | No `cargo-timing*.html` report found or HTML `UNIT_DATA` parsing failed. |
| `UnsloppyError::CrateContext(String)` | `crate_context()` | `Cargo.toml` is missing or malformed. |
| `UnsloppyError::Hooks(String)` | `hooks()` | Reading or writing client hook configs failed. |
| `UnsloppyError::Sync(String)` | `sync_harnesses()` | Generating or drift-checking canonical `ai/` harness files failed. |

---

## 7. Complete Practical Recipes

### 7.1 `xtask` Pre-Commit & CI Gate Runner

```rust
use unsloppy::{CheckRequest, GateRequest, Status, Unsloppy, UnsloppyError};

pub fn run_xtask(mode: &str) -> Result<(), UnsloppyError> {
    let client = Unsloppy::new(".");

    match mode {
        "pre-commit" => {
            let outcome = client.check(CheckRequest::changed().strict())?;
            if !outcome.is_clean() {
                eprintln!("{}", outcome.render_human());
                std::process::exit(2);
            }
        }
        "ci" => {
            let report = client.gate(
                GateRequest::pre_pr()
                    .fail_fast()
                    .with_tools(["audit", "geiger"])
                    .timeout_secs(900)
                    .receipt(".unsloppy/receipt.json"),
            )?;

            if report.receipt.status != Status::Pass || report.receipt.tainted {
                eprintln!(
                    "CI gate failed (status={}, tainted={}): {:?}",
                    report.receipt.status.as_str(),
                    report.receipt.tainted,
                    report.receipt.taint_reasons
                );
                std::process::exit(2);
            }
        }
        other => {
            eprintln!("Unknown xtask mode '{other}'. Expected `pre-commit` or `ci`.");
            std::process::exit(1);
        }
    }

    Ok(())
}
```

### 7.2 Integration Test: Zero Static Regressions + Clean DSM Matrix

```rust
use unsloppy::{CheckRequest, SelftestKeepMode, SyncMode, Unsloppy};

#[test]
fn workspace_static_checks_and_dsm_stay_clean() {
    let client = Unsloppy::new(env!("CARGO_MANIFEST_DIR"));

    // 1. Zero D0 errors or warnings
    let check = client
        .check(CheckRequest::full_repo().strict())
        .expect("static check should run");
    assert!(check.is_clean(), "static findings:\n{}", check.render_human());

    // 2. Strict lower-triangular crate Dependency Structure Matrix (DSM)
    let dsm = client.dsm().expect("DSM calculation should succeed");
    assert!(
        dsm.upper_violations.is_empty(),
        "upper-triangular crate dependency violations:\n{}",
        dsm.render_human()
    );

    // 3. Canonical ai/ files and generated plugins stay in sync
    let sync = client
        .sync_harnesses(SyncMode::Check)
        .expect("harness sync check should succeed");
    assert!(sync.in_sync, "drifted AI harness files: {:?}", sync.drifted);

    // 4. Planted-defect self-verification passes
    let selftest = client.selftest(SelftestKeepMode::Cleanup);
    assert!(selftest.passed, "{}", selftest.render_human());
}
```

### 7.3 Filtered JSON / SARIF Programmatic Reporting

```rust
use unsloppy::{
    CheckRequest, FalsePositiveFilter, FindingFilter, GroupBy, Lang, OutputFormat,
    RenderOptions, Severity, Unsloppy, UnsloppyError, Verbosity,
};

pub fn export_rust_sarif_and_json() -> Result<(), UnsloppyError> {
    let client = Unsloppy::new(".");

    let filter = FindingFilter {
        severity: Some(Severity::Error),
        false_positives: FalsePositiveFilter::Exclude,
        ..FindingFilter::default()
    };

    let render = RenderOptions {
        group_by: GroupBy::Workspace,
        verbosity: Verbosity::Verbose,
        fields: vec![
            "rule_id".into(),
            "file".into(),
            "line".into(),
            "what".into(),
            "fix".into(),
        ],
        sections: vec!["errors".into(), "score".into(), "findings".into()],
    };

    let outcome = client.check(
        CheckRequest::full_repo()
            .strict()
            .lang(Lang::Rust)
            .filter(filter)
            .render_options(render),
    )?;

    if !outcome.is_clean() {
        let json_report = outcome.render(OutputFormat::Json);
        let sarif_report = outcome.render(OutputFormat::Sarif);
        std::fs::write("unsloppy-report.json", json_report).ok();
        std::fs::write("unsloppy-report.sarif", sarif_report).ok();
    }

    Ok(())
}
```

### 7.4 Auditing `Cargo.lock`, Crate Context, Timings, Doctor, Hooks & Harness Sync

```rust
use std::path::Path;
use unsloppy::{
    ApplyMode, HookMode, HookProvider, ProbeLevel, SelftestKeepMode, SyncMode, Unsloppy,
    UnsloppyError,
};

pub fn inspect_repo_health() -> Result<(), UnsloppyError> {
    let client = Unsloppy::new(".");

    // 1. Layered config sources
    let (cfg, sources) = client.config()?;
    println!("Config sources: {sources:?}; max_prod_file_lines={}", cfg.max_prod_file_lines);

    // 2. Doctor toolchain & cache probes
    let checks = client.doctor();
    for c in &checks {
        if c.level == ProbeLevel::Blocking {
            eprintln!("[BLOCKING] {}: {} -> {}", c.name, c.observation, c.action);
        }
    }

    // 3. Cargo.lock duplicates, git deps, native TLS, workspace features
    let deps = client.deps()?;
    println!("{}", deps.render_human());

    // 4. Offline crate context (edition, MSRV, direct deps, ecosystem cards)
    let ctx = client.crate_context()?;
    println!(
        "Edition={:?}, MSRV={:?}, crates={}, direct_deps={}",
        ctx.edition,
        ctx.rust_version,
        ctx.workspace_crates.len(),
        ctx.direct_deps.len()
    );

    // 5. Optional build timings (if `cargo build --timings` was run)
    if let Ok(timings) = client.timings(None) {
        println!("{}", timings.render_human());
    } else if Path::new("target/cargo-timings").is_dir() {
        eprintln!("Run `cargo build --timings` to refresh timing HTML.");
    }

    // 6. Preview init, hooks, harness sync, and selftest without mutating disk
    let _init_plan = client.init(ApplyMode::DryRun)?;
    let _hook_plan = client.hooks(HookProvider::All, HookMode::DryRun)?;
    let _sync = client.sync_harnesses(SyncMode::Check)?;
    let _selftest = client.selftest(SelftestKeepMode::Cleanup);

    Ok(())
}
```

---

## 8. Complete Re-Exported Types Reference

Every supporting type below is re-exported at the crate root `unsloppy::*` from `crates/unsloppy/src/lib.rs`:

### Configuration & Core Contracts (`core_contract`)
- **`load_repo_config(root: &Path) -> Result<RepoConfig, String>`** and **`load_repo_config_with_sources(root: &Path) -> Result<(RepoConfig, Vec<String>), String>`**
- **`RepoConfig`**: `languages`, `max_prod_file_lines`, `max_prod_file_lines_by_lang`, `layer_order`, `crate_order`, `exclude_dirs`, `disabled_rules`, `wire_dto_types`, `wire_client_dirs`, `rust_feature_selection`, `rust_target`, `rust_deep_checks`, `rust_min_coverage_lines`, `ts_layer_order`, `ts_tla_specs`, `custom_rules`, plus `max_lines_for(&self, lang: Lang) -> usize`.
- **`RuleSpec`**: `id`, `lang`, `layer`, `default_severity`, `summary`, `why`, `fix`.
- **`Finding`**: `rule_id`, `lang`, `layer`, `severity`, `file`, `line`, `what`, `why`, `fix`, `snippet`.
- **`Lang`**: `Agnostic`, `Rust`, `Go`, `TypeScript`, `CrossWire` (`.as_str()`, `.parse()`).
- **`Layer`**: `StaticD0`, `BuildD1`, `RuntimeD2`, `AiAuditA1` (`.as_str()`).
- **`Severity`**: `Error`, `Warning` (`.as_str()`).
- **`Phase`**: `Init`, `PreCommit`, `PostBuild`, `PrePr` (`.parse()`).
- **`Status`**: `Pass`, `Fail`, `Degraded` (`.as_str()`).
- **`StrictMode`**: `Standard`, `Strict`.
- **`OutputFormat`**: `Human`, `Json`, `Jsonl`, `Markdown`, `Tsv`, `Compact`, `Sarif`, `Github`.
- **`StepResult`**: `name`, `layer`, `status`, `duration_ms`, `summary`, `details`, `test_counts`.
- **`VerificationReceipt`**: `schema_version`, `generated_at`, `git_head`, `git_dirty`, `toolchain_versions`, `lockfile_hashes`, `status`, `tainted`, `taint_reasons`, `verified_steps`, `failed_steps`, `degraded_steps`, `skipped_steps`, `assumptions`, `audit`, `tests`.

### Filtering, Rendering & Receipt Diffs (`core_receipt`)
- **`FindingFilter`**: `rule`, `file`, `directory`, `workspace`, `tool`, `severity`, `finding_type`, `complexity`, `stage`, `certainty`, `false_positives` (`.is_empty()`, `.matches(&Finding)`).
- **`FalsePositiveFilter`**: `Include`, `Only`, `Exclude` (`.parse()`).
- **`GroupBy`**: `Type`, `File`, `Directory`, `Workspace`, `Tool`, `Severity`, `Language`, `Complexity`, `Stage`, `Certainty`, `FalsePositive`, `Priority`, `Rule` (`.parse()`, `.as_str()`).
- **`RenderOptions`**: `group_by`, `verbosity`, `fields`, `sections`.
- **`Verbosity`**: `Quiet`, `Normal`, `Verbose` (`.parse()`, `.as_str()`).
- **`render_check_with_options(findings, summary, format, opts) -> String`**
- **`ReceiptDiff`** & **`diff_receipts(base, head) -> ReceiptDiff`**

### Runner, Packs & Selftest (`core_runner`)
- **`LanguagePack`** trait (`lang`, `rules`, `rule_probes`, `detect`, `scan_static`, `collect_provenance`, `run_build_steps`, `doctor_probes`, `init_actions`).
- **`ScanScope`**: `FullRepo`, `ChangedOnly`.
- **`ApplyMode`**: `DryRun`, `Apply`.
- **`FailFastMode`**: `RunAll`, `StopOnFailure`.
- **`CheckOptions`** (`scope`, `lang_filter`, `today_ymd`, `default_now()`) & **`CheckReport`** (`findings`, `summary`, `assumptions`).
- **`GateOptions`** (`phase`, `lang_filter`, `skip_steps`, `with_steps`, `fail_fast`, `receipt_path`, `today_ymd`, `generated_at`, `default_now(phase)`) & **`GateReport`** (`check`, `steps`, `receipt`).
- **`DoctorCheck`** (`name`, `level`, `observation`, `action`) & **`ProbeLevel`** (`Healthy`, `Degraded`, `Blocking`).
- **`InitAction`** (`rel_path`, `purpose`, `disposition`, `content`, `executable`).
- **`SelftestKeepMode`** (`Cleanup`, `Keep`) & **`SelftestReport`** (`passed`, `total`, `caught`, `failed`, `scratch_dir`, `rows`, `.to_json_value()`, `.render_human()`).

### Architecture & Rust Analysis (`core_scanner` & `pack_rust`)
- **`DsmReport`** (`order`, `matrix`, `upper_violations`, `metrics`, `.render_human()`, `.to_json_value()`), **`build_dsm`**, **`load_workspace_graph`**.
- **`CargoDepsReport`** (`total_packages`, `duplicate_crates`, `native_tls_crates`, `git_crates`, `declared_features`, `.into_json_value()`, `.render_human()`).
- **`TimingsReport`** (`source_file`, `slowest_units`, `.into_json_value()`, `.render_human()`).
- **`CrateContextReport`** (`edition`, `rust_version`, `policy`, `workspace_crates`, `direct_deps`, `dep_features`, `matched_guides`, `markdown`, `.to_json_value()`).

### AI Harness Hooks & Sync (`ai_harness`)
- **`HookProvider`**: `Claude`, `Codex`, `Cursor`, `Antigravity`, `Git`, `All` (`.parse()`, `.as_str()`).
- **`HookMode`**: `DryRun`, `Apply`.
- **`HookInstallReport`**: `dry_run`, `actions` (`.to_json_value()`, `.render_human()`).
- **`SyncMode`**: `Write`, `Check`.
- **`SyncReport`**: `in_sync`, `total_files`, `written`, `drifted`, `unchanged` (`.to_json_value()`).
