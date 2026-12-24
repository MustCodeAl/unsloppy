# Programmatic Rust Library API (`unsloppy`)

The `unsloppy` workspace crate (`crates/unsloppy`, package name `unsloppy`) exposes static analysis, staged verification gates, layered configuration loading, workspace Dependency Structure Matrix (DSM) checks, `Cargo.lock` dependency audits, build-timings parsing, offline crate-context generation, hook installation, and AI harness drift checks directly in Rust without spawning the `unsloppy` CLI subprocess.

Use it inside `xtask` runners, integration tests, custom build tools, or internal developer CLIs.

## 1. Add the Dependency

`unsloppy` targets Rust **1.100+** (`edition = "2024"`) and is consumed as a Git dependency pinned to a release tag:

```toml
[dependencies]
unsloppy = { git = "https://github.com/MustCodeAl/unsloppy.git", tag = "v0.6.0" }
```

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

    // Run the post-build verification gate (D0 + D1)
    let gate = client.gate(GateRequest::post_build().receipt(".unsloppy/receipt.json"))?;
    println!("Receipt tainted: {}", gate.receipt.tainted);

    Ok(())
}
```

## 3. `Unsloppy` Client Methods

Bind a client to a repository root with `Unsloppy::new(root)`.

| Method | Signature | Behavior |
|---|---|---|
| `Unsloppy::new` | `fn new(root: impl Into<PathBuf>) -> Self` | Creates a client targeting `root`. |
| `root` | `fn root(&self) -> &Path` | Returns the configured repository root path. |
| `Unsloppy::packs` | `fn packs() -> &'static [&'static dyn LanguagePack]` | Returns all built-in language packs (`Rust`, `Go`, `TypeScript`, `Wire`). |
| `Unsloppy::rules` | `fn rules() -> Vec<&'static RuleSpec>` | Returns every registered deterministic D0 rule specification (`CORE_*` plus all packs). |
| `config` | `fn config(&self) -> Result<(RepoConfig, Vec<String>), UnsloppyError>` | Loads layered configuration (`defaults < global < mise < project < local < env`) along with active source labels. |
| `doctor` | `fn doctor(&self) -> Vec<DoctorCheck>` | Probes the system toolchain (via `probe_system_tool`), companion integrations, and build-cache conflicts. |
| `init` | `fn init(&self, mode: ApplyMode) -> Result<Vec<InitAction>, UnsloppyError>` | Previews (`ApplyMode::DryRun`) or writes (`ApplyMode::Apply`) starter guardrails, `unsloppy.toml`, and hooks. |
| `check` | `fn check(&self, request: CheckRequest) -> Result<CheckOutcome, UnsloppyError>` | Runs sub-second static D0 checks and companion findings (`deslop-please`, `cargo-deslopfy`, `tokensave`, `anti-slop`). |
| `gate` | `fn gate(&self, request: GateRequest) -> Result<GateReport, UnsloppyError>` | Runs a staged verification gate (`pre-commit`, `post-build`, or `pre-pr`) and returns step results plus a receipt. |
| `dsm` | `fn dsm(&self) -> Result<DsmReport, UnsloppyError>` | Computes the workspace Dependency Structure Matrix (DSM), crate coupling metrics, and upper-triangular violations. |
| `deps` | `fn deps(&self) -> Result<CargoDepsReport, UnsloppyError>` | Audits `Cargo.lock` for duplicate crate versions, git sources, native TLS crates, and workspace features. |
| `timings` | `fn timings(&self, explicit_file: Option<&Path>) -> Result<TimingsReport, UnsloppyError>` | Parses `cargo build --timings` HTML reports and marks slow crates with duplicate `Cargo.lock` versions. |
| `crate_context` | `fn crate_context(&self) -> Result<CrateContextReport, UnsloppyError>` | Generates offline crate-context guidance from `Cargo.toml` and `Cargo.lock`. |
| `selftest` | `fn selftest(&self, keep: SelftestKeepMode) -> SelftestReport` | Runs live planted-defect verification across all static rules and receipt diff probes. |
| `hooks` | `fn hooks(&self, provider: HookProvider, mode: HookMode) -> Result<HookInstallReport, UnsloppyError>` | Previews (`HookMode::DryRun`) or installs (`HookMode::Apply`) verification hooks for AI clients and git. |
| `sync_harnesses` | `fn sync_harnesses(&self, mode: SyncMode) -> Result<SyncReport, UnsloppyError>` | Syncs (`SyncMode::Write`) or drift-checks (`SyncMode::Check`) canonical `ai/` plugin, skill, and agent files. |

## 4. Static Checks: `CheckRequest` & `CheckOutcome`

### Building a `CheckRequest`

`CheckRequest` defaults to scanning the entire repository (`ScanScope::FullRepo`) in standard severity mode (`StrictMode::Standard`, failing only on errors).

- `CheckRequest::full_repo()`: scans all tracked and unignored files in the workspace.
- `CheckRequest::changed()`: scans only uncommitted and untracked git files (plus manifests).
- `.strict()`: fails `CheckOutcome::is_clean()` on warnings in addition to errors.
- `.lang(lang: Lang)`: restricts scanning to one pack (`Lang::Rust`, `Lang::Go`, `Lang::TypeScript`, `Lang::CrossWire`, or `Lang::Agnostic`).
- `.filter(filter: FindingFilter)`: narrows findings by rule ID, file substring, directory prefix, workspace member, tool, severity, finding type, complexity, stage, certainty, or false-positive policy (`FalsePositiveFilter`).
- `.render_options(render: RenderOptions)`: sets grouping (`GroupBy`), verbosity (`Verbosity::Quiet`, `Verbosity::Normal`, `Verbosity::Verbose`), JSON finding `fields`, and top-level JSON `sections`.

### Inspecting `CheckOutcome`

`CheckOutcome` exposes:

- `outcome.report: CheckReport` containing `findings: Vec<Finding>`, `summary: AuditSummary` (`files_scanned`, `errors`, `warnings`, `waived_count`, `stale_waivers`, `score`, `duration_ms`), and `assumptions: CodeAssumptions`.
- `outcome.is_clean() -> bool`: returns `true` when `errors == 0` (and `warnings == 0` if `.strict()` was set).
- `outcome.render(format: OutputFormat) -> String`: renders findings in any supported format (`OutputFormat::Human`, `Json`, `Jsonl`, `Markdown`, `Tsv`, `Compact`, `Sarif`, `Github`).
- `outcome.render_human() -> String`: shorthand for `outcome.render(OutputFormat::Human)` with the 10-cell score meter and inline code snippets on blocking errors.

```rust
use unsloppy::{
    CheckRequest, FalsePositiveFilter, FindingFilter, GroupBy, Lang, OutputFormat,
    RenderOptions, Severity, Unsloppy, UnsloppyError, Verbosity,
};

fn check_rust_errors() -> Result<(), UnsloppyError> {
    let client = Unsloppy::new(".");
    let filter = FindingFilter {
        severity: Some(Severity::Error),
        false_positives: FalsePositiveFilter::Exclude,
        ..FindingFilter::default()
    };
    let render = RenderOptions {
        group_by: GroupBy::File,
        verbosity: Verbosity::Verbose,
        fields: Vec::new(),
        sections: Vec::new(),
    };

    let outcome = client.check(
        CheckRequest::full_repo()
            .strict()
            .lang(Lang::Rust)
            .filter(filter)
            .render_options(render),
    )?;

    if !outcome.is_clean() {
        let sarif = outcome.render(OutputFormat::Sarif);
        println!("{sarif}");
    }
    Ok(())
}
```

## 5. Verification Gates: `GateRequest` & `GateReport`

### Building a `GateRequest`

Construct a gate for a lifecycle phase using `GateRequest::pre_commit()`, `GateRequest::post_build()`, `GateRequest::pre_pr()`, or `GateRequest::new(phase: Phase)`.

- `.strict()`: flags warnings or degraded optional steps as strict policy failures.
- `.fail_fast()`: stops running later build steps after the first failing step (`FailFastMode::StopOnFailure`).
- `.lang(lang: Lang)`: restricts gate execution to one language pack.
- `.receipt(path: impl Into<String>)`: writes the verification receipt JSON atomically to `path` (for example `".unsloppy/receipt.json"`).
- `.with_tools(tools)`: enables extra deep Rust tools (`"audit"`, `"geiger"`, `"llvm-cov"`, `"careful"`, `"mutants"`, `"anneal"`, `"hakari"`, `"vet"`, `"rust-anything"`, `"fast-anything"`, `"all"`).
- `.skip_steps(steps)`: skips named steps (marks the emitted receipt `TAINTED`).
- `.only_steps(steps)`: runs only named steps (marks the emitted receipt `TAINTED`).
- `.timeout_secs(secs: u64)`: overrides the per-step timeout in seconds.

### Inspecting `GateReport` and Diffing Receipts

`GateReport` contains:

- `check: CheckReport`: static D0 results.
- `steps: Vec<StepResult>`: each executed step's `name`, `layer`, `status` (`Pass`, `Fail`, `Degraded`), `duration_ms`, `summary`, `details`, and optional `test_counts`.
- `receipt: VerificationReceipt`: tamper-evident receipt with `status`, `tainted`, `taint_reasons`, `verified_steps`, `failed_steps`, `degraded_steps`, `skipped_steps`, `assumptions`, `audit`, `tests`, `toolchain_versions`, and `lockfile_hashes`.

Compare two receipts programmatically with the re-exported `diff_receipts(&base, &head) -> ReceiptDiff` function:

```rust
use unsloppy::{GateRequest, Status, Unsloppy, UnsloppyError, diff_receipts};

fn run_pre_pr_gate() -> Result<(), UnsloppyError> {
    let client = Unsloppy::new(".");
    let report = client.gate(
        GateRequest::pre_pr()
            .strict()
            .fail_fast()
            .with_tools(["audit", "geiger"])
            .timeout_secs(900)
            .receipt(".unsloppy/receipt.json"),
    )?;

    assert_eq!(report.receipt.status, Status::Pass);
    assert!(!report.receipt.tainted, "reasons: {:?}", report.receipt.taint_reasons);

    // Example self-diff; in CI, compare a base branch receipt against report.receipt
    let diff = diff_receipts(&report.receipt, &report.receipt);
    assert!(!diff.regressed);
    Ok(())
}
```

## 6. Error Handling: `UnsloppyError`

All fallible client methods return `Result<T, UnsloppyError>`. `UnsloppyError` derives `Debug` and `thiserror::Error` with nine structured variants:

| Variant | Returned By |
|---|---|
| `UnsloppyError::Config(String)` | `config()`, `dsm()` when a discovered config file or env value is malformed. |
| `UnsloppyError::Check(String)` | `check()` when config loading or static scanning fails. |
| `UnsloppyError::Gate(String)` | `gate()` when config loading, step orchestration, or receipt persistence fails. |
| `UnsloppyError::Init(String)` | `init()` when writing starter guardrails or hooks fails. |
| `UnsloppyError::Deps(String)` | `deps()` when `Cargo.lock` is missing or unreadable. |
| `UnsloppyError::Timings(String)` | `timings()` when no `cargo-timing*.html` report exists or parsing fails. |
| `UnsloppyError::CrateContext(String)` | `crate_context()` when `Cargo.toml` is missing or malformed. |
| `UnsloppyError::Hooks(String)` | `hooks()` when reading or writing client hook configs fails. |
| `UnsloppyError::Sync(String)` | `sync_harnesses()` when generating or checking AI harness files fails. |

## 7. Architecture, Dependency & Maintenance Recipes

```rust
use unsloppy::{ApplyMode, HookMode, HookProvider, SelftestKeepMode, SyncMode, Unsloppy, UnsloppyError};

fn audit_repo() -> Result<(), UnsloppyError> {
    let client = Unsloppy::new(".");

    // 1. Inspect layered configuration sources
    let (cfg, sources) = client.config()?;
    println!("Active config sources: {sources:?}; max lines: {}", cfg.max_prod_file_lines);

    // 2. Enforce lower-triangular crate DSM
    let dsm = client.dsm()?;
    assert!(
        dsm.upper_violations.is_empty(),
        "DSM layering violations:\n{}",
        dsm.render_human()
    );

    // 3. Audit Cargo.lock duplicates and git/native-TLS crates
    let deps = client.deps()?;
    println!("{}", deps.render_human());

    // 4. Generate offline crate-context markdown
    let ctx = client.crate_context()?;
    println!("Rust edition: {:?}, direct deps: {}", ctx.edition, ctx.direct_deps.len());

    // 5. Preview starter init actions and hooks without modifying disk
    let _init_plan = client.init(ApplyMode::DryRun)?;
    let _hook_plan = client.hooks(HookProvider::All, HookMode::DryRun)?;

    // 6. Verify AI harness files are in sync and run live planted-defect selftests
    let sync = client.sync_harnesses(SyncMode::Check)?;
    assert!(sync.in_sync, "drifted files: {:?}", sync.drifted);

    let self_check = client.selftest(SelftestKeepMode::Cleanup);
    assert!(self_check.passed, "{}", self_check.render_human());

    Ok(())
}
```

## 8. Re-Exported Types

`unsloppy` re-exports the supporting types needed by callers so you do not need to add internal workspace crates directly:

- **Core contracts**: `Finding`, `Lang`, `Layer`, `OutputFormat`, `Phase`, `RepoConfig`, `RuleSpec`, `Severity`, `Status`, `StepResult`, `StrictMode`, `VerificationReceipt`, `load_repo_config`, `load_repo_config_with_sources`.
- **Filtering, rendering & receipt diffs**: `FalsePositiveFilter`, `FindingFilter`, `GroupBy`, `RenderOptions`, `Verbosity`, `render_check_with_options`, `ReceiptDiff`, `diff_receipts`.
- **Runner & packs**: `ApplyMode`, `CheckOptions`, `CheckReport`, `DoctorCheck`, `FailFastMode`, `GateOptions`, `GateReport`, `InitAction`, `LanguagePack`, `ProbeLevel`, `ScanScope`, `SelftestKeepMode`, `SelftestReport`.
- **Architecture & Rust analysis**: `DsmReport`, `build_dsm`, `load_workspace_graph`, `CargoDepsReport`, `TimingsReport`, `CrateContextReport`.
- **AI harness & hooks**: `HookInstallReport`, `HookMode`, `HookProvider`, `SyncMode`, `SyncReport`.
