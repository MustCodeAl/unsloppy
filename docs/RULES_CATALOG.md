# D0 Static Rules Catalog, Companions, Custom Rules & Waivers

`unsloppy check` executes **98 deterministic `D0` static rules** across `CORE_*` (11), `RUST_*` (54), `GO_*` (18), `TS_*` (11), and `WIRE_*` (4) in under 500 ms without invoking a compiler or an LLM. When installed in your workspace, it also ingests structured findings from `deslop-please` (`v0.3.0+`), `cargo-deslopfy` (`v0.5.0+`), `anti-slop` (`v4.1+`), `tokensave`, and Rust ecosystem/deep tools (`cargo-audit`, `cargo-vet`, `cargo-hakari`, `cargo-geiger`, `cargo-anneal`, `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`, `rust-anything`, `fast-anything`).

Every finding reports **What failed**, **Why it matters**, and **Exact Fix instructions**, and can be inspected from the CLI or MCP:

```bash
unsloppy rules                         # list all 98 native D0 rules
unsloppy rules --lang rust             # filter by rust, go, typescript (ts), wire, or agnostic
unsloppy rules --query timeout         # search IDs, summaries, rationales, and fixes
unsloppy rules show RUST_PROD_UNWRAP   # print full summary, why, and fix for one rule
```

---

## 1. How AST + Lexical Hybrid Scanning Works

Each language pack combines AST parsing for structural accuracy with automatic lexical fallback so incomplete edits never crash `D0`:

- **Rust (`pack-rust`)**: Parses `.rs` files once via `syn::parse_file` with `proc-macro2` (`span-locations`) for region stripping (`#[cfg(test)]`, `impl Drop`), multi-line function signatures, `std::sync::Mutex`/`RwLock` guards held across `.await`, bounded container-macro descent (`cfg_if!`, `select!`, `join!`), call-graph `Regex::new` caching checks, UTF-8 byte-slice bounds checks, BeautifulRust rules, and Rust API Guidelines (`R1`–`R50`) AST checks.
- **Go (`pack-go`)**: Parses `.go` files via `tree-sitter-go` for scope-accurate loop/closure analysis (`defer` and `time.After` inside `for` loops), HTTP handler context propagation, background goroutine UI mutations (`PostUI`), render-body signal writes (`ui.Node`), and root + nested monorepo `.go-arch-lint.yml` v3 import boundaries.
- **TypeScript (`pack-ts`)**: Parses `.ts`/`.tsx` files via `oxc_parser` backed by thread-local `oxc_allocator` arenas for `any` detection, `as unknown as T` / `as any as T` double-cast type laundering, `async` functions without `await`, voided promises, and `ts_layer_order` architectural import checks.
- **Automatic Lexical Fallback**: If a source file has syntax errors or incomplete mid-edit tokens that fail AST parsing, the pack transparently falls back to its comment/string-stripped line scanner (`strip.rs` + lexical predicates) so static checks remain fast and resilient while editing.

---

## 2. Complete Native D0 Rules Reference (98 Rules)

### 2.1 `CORE_*` — Language-Agnostic & GitHub Actions Rules (11)

Enforced across all source files, manifests, waivers, workspace crate DAGs, and `.github/workflows/*.yml`:

| Rule ID | Severity | Summary | Fix |
|---|---|---|---|
| `CORE_HARDCODED_SECRET` | `error` | Hardcoded API token or private key literal found in non-test code. | Read the secret from an environment variable or encrypted secret store instead of embedding it in source code. |
| `CORE_LARGE_FILE` | `warning` | Production source file exceeds `max_prod_file_lines` in `unsloppy.toml` / `deslop.toml` (default: `800` lines; overridable per language via `max_prod_file_lines_by_lang`). | Split cohesive responsibilities into smaller focused modules under the same domain directory. |
| `CORE_TRIVIAL_WAIVER` | `error` | Inline or project waiver lacks a concrete technical justification. | Write a concrete explanation (`>= 12` chars) naming the invariant or external constraint that makes this exception safe. |
| `CORE_NON_ATOMIC_SECRET_WRITE` | `error` | Direct non-atomic write to a credential, token, or config file. | Write to a sibling temporary file in the same directory, flush/fsync to disk, and atomically rename into place. |
| `CORE_CRYPTIC_ERROR_COPY` | `warning` | Error constructor emits a bare or vague message such as `"error"` or `"failed"`. | Rewrite the error message to state what failed, the relevant path/value, and what action fixes it. |
| `CORE_BOUNDARY_DAG` | `error` | Workspace crate dependency violates layer ordering or introduces a dependency cycle. | Move shared contracts into a lower-layer crate matching `layer_order` / `crate_order` in `unsloppy.toml` so dependencies only point downward without cycles. |
| `CORE_EXPIRED_WAIVER` | `error` | Project waiver has passed its `expires_on` deadline. | Resolve the underlying finding and delete the waiver entry from `.unsloppy/waivers.json` (or legacy `.deslop/waivers.json`). |
| `CORE_STALE_WAIVER` | `warning` | Project waiver matches zero findings or references a missing file. | Remove unused entries from `.unsloppy/waivers.json` (or legacy `.deslop/waivers.json`). |
| `CORE_GHA_TEMPLATE_INJECTION` | `error` | GitHub Actions `run:` script directly interpolates untrusted `${{ github.event.* }}` input. | Bind `${{ ... }}` to a step `env:` variable and reference it via quoted `"$VAR"` inside `run:`. |
| `CORE_GHA_UNSAFE_TRIGGER_OR_PERMS` | `warning` | GitHub Actions workflow uses `permissions: write-all` or checks out untrusted PR head under `pull_request_target`. | Declare minimal `permissions` (`contents: read`) and avoid checking out `github.event.pull_request.head.*` under `pull_request_target`. |
| `CORE_GHA_TAR_MACOS_METADATA` | `warning` | GitHub Actions workflow creates a `tar` archive without `COPYFILE_DISABLE=1` or `--no-mac-metadata`. | Prefix the command with `COPYFILE_DISABLE=1 tar ...` or pass `--no-mac-metadata` (or set `COPYFILE_DISABLE: "1"` in step `env:`). |

---

### 2.2 `RUST_*` — Rust, Cargo, BeautifulRust & API Guidelines Rules (54)

Covers panic/crash safety, async & lock hazards, resource bounds, `unsafe` invariants, `Cargo.toml` hygiene, BeautifulRust lint rules, and Rust API Guidelines (`R1`–`R50`):

| Rule ID | Severity | Summary | Fix |
|---|---|---|---|
| `RUST_PROD_UNWRAP` | `error` | Production code calls `.unwrap()` or `.expect()`, which panics and crashes on `Err`/`None`. | Propagate errors with `?`, use pattern matching (`let ... else`), or handle the fallback explicitly. |
| `RUST_PROD_PANIC` | `error` | Production code invokes `panic!`, `unimplemented!`, or `unreachable!`. | Return a descriptive `Result::Err` or handle all enum variants safely without panicking. |
| `RUST_DROP_PANIC` | `error` | `impl Drop` contains a panicking call (`.unwrap()`, `.expect()`, or `panic!`). | Log cleanup errors, ignore non-critical ones explicitly with a comment, or expose an explicit `close() -> Result<...>` method. |
| `RUST_DBG_OR_TODO` | `warning` | Leftover `dbg!` or `todo!` macro found in production code. | Remove `dbg!` debug statements and replace `todo!` with the finished implementation or `Result::Err`. |
| `RUST_UNDOCUMENTED_UNSAFE` | `error` | `unsafe` block or item lacks an adjacent `// SAFETY:` invariant comment. | Eliminate `unsafe` if safe Rust works, or document the exact safety invariant in a `// SAFETY: ...` comment right above. |
| `RUST_WEAK_SAFETY_COMMENT` | `warning` | `// SAFETY:` comment is too short or uses placeholder words instead of a real invariant. | State the concrete invariant upheld by callers or prior checks (at least 12 characters). |
| `RUST_ALLOW_WITHOUT_REASON` | `warning` | `#[allow(...)]` suppresses a compiler or Clippy lint without a `reason = "..."` attribute. | Fix the underlying lint, or write `#[expect(lint, reason = "concrete invariant")]`. |
| `RUST_BROAD_ALLOW` | `error` | `#[allow(...)]` disables a broad lint group such as `warnings`, `unused`, or `clippy::all`. | Target only the exact single lint needed with `#[expect(exact::lint, reason = "...")]`. |
| `RUST_TRIVIAL_LINT_REASON` | `error` | `#[allow]` or `#[expect]` uses a trivial `reason = "..."` placeholder. | Replace `reason = "..."` with a clear `>= 12` char explanation of the invariant or constraint. |
| `RUST_PRINTLN_IN_LIB` | `warning` | Library crate calls `println!` or `eprintln!` directly inside library code. | Return structured data or errors, or emit logs through an injected callback/tracing facade. |
| `RUST_RAW_BOOL_PARAM` | `warning` | Function takes a raw `bool` parameter instead of a named two-variant enum. | Define a semantic enum (for example `enum SaveMode { DryRun, Apply }`) and accept that enum instead. |
| `RUST_BOX_DYN_ERROR_API` | `warning` | Public function returns type-erased `Box<dyn Error>` in its signature. | Return a concrete domain error enum or a self-explanatory error type (`Result<T, MyError>`). |
| `RUST_MUTEX_ACROSS_AWAIT` | `error` | `std::sync::Mutex` or `RwLock` used inside an `async fn` containing `.await`. | Drop the guard inside a tight `{ ... }` block before `.await`, read an immutable snapshot (RCU / `Arc::clone`), or use an async-aware lock. |
| `RUST_BLOCKING_IN_ASYNC` | `warning` | Synchronous blocking call (`std::thread::sleep` or `std::fs::`) inside an `async fn`. | Use async timer/filesystem APIs or offload blocking work via `spawn_blocking`. |
| `RUST_SILENT_ERROR_DROP` | `error` | `let _ = ...` silently discards the result of a fallible I/O or channel operation. | Propagate the error with `?`, match it explicitly, or handle the failure before continuing. |
| `RUST_TRANSMUTE` | `error` | Production code uses `mem::transmute` for unchecked type reinterpretation. | Use safe conversions (`from_le_bytes`, `bytemuck`, explicit `From`/`TryFrom`, or safe destructuring). |
| `RUST_UNBOUNDED_CHANNEL` | `warning` | Unbounded MPSC channel created without backpressure limits. | Use a bounded channel (`std::sync::mpsc::sync_channel(cap)` or `tokio::sync::mpsc::channel(cap)`) matching your backpressure budget. |
| `RUST_UNREAD_PIPED_STDIO` | `error` | Spawns a child process with `Stdio::piped()` without draining its pipes or calling `wait_with_output`. | Call `.wait_with_output()`, drain `.stdout.take()` / `.stderr.take()`, or route stdio to `Stdio::null()`/`inherit()`. |
| `RUST_UNBOUNDED_DEFLATE` | `error` | `DeflateDecoder::new(...).read_to_end(...)` reads compressed data without a `.take(limit)` cap. | Wrap the decoder in `.take(MAX_BYTES)` before calling `read_to_end` or `read_to_string`. |
| `RUST_SQLITE_DEFERRED_TX` | `error` | SQLite write transaction uses default `DEFERRED` mode instead of `IMMEDIATE`. | Start write transactions with `BEGIN IMMEDIATE` (for example `conn.transaction_with_behavior(TransactionBehavior::Immediate)`). |
| `RUST_UNCACHED_REGEX` | `warning` | `Regex::new(...)` compiles a regular expression outside `OnceLock`/`LazyLock`. | Cache compiled regexes once using `static RE: OnceLock<Regex>` or `LazyLock<Regex>`, or use plain prefix/substring checks. |
| `RUST_WILDCARD_REEXPORT` | `warning` | Public wildcard re-export (`pub use foo::*;`) blurs module boundaries. | Explicitly list the symbols you intend to export: `pub use foo::{TypeA, fn_b};`. |
| `RUST_MISSING_MOD_FILE` | `error` | Out-of-line `mod <name>;` declaration does not match any `.rs` file on disk. | Create the missing `<name>.rs` or `<name>/mod.rs` file, or remove the unused `mod` declaration. |
| `RUST_CLONE_DENSITY` | `warning` | Single production Rust file contains 8 or more `.clone()` calls. | Borrow slices/references (`&str`, `&[T]`) or pass `Arc` handles instead of cloning owned values repeatedly. |
| `RUST_UNPINNED_GIT_DEP` | `warning` | `Cargo.toml` pulls a `git = "..."` dependency without pinning `rev = "..."` or `tag = "..."`. | Pin the exact commit hash (`rev = "<sha>"`) or immutable release `tag` in `Cargo.toml`. |
| `RUST_WILDCARD_DEP_VERSION` | `warning` | `Cargo.toml` specifies a wildcard `"*"` dependency version. | Specify an explicit Semantic Versioning requirement such as `"1.0"`. |
| `RUST_TOKIO_FULL_IN_LIB` | `warning` | Library crate enables `tokio` with `features = ["full"]`. | List only the specific Tokio features the library actually uses (for example `features = ["sync"]`). |
| `RUST_OPENSSL_SYS_DEP` | `warning` | `Cargo.toml` depends on `openssl` or `openssl-sys`. | Prefer pure-Rust TLS (`rustls`) or std-only tooling when no C OpenSSL ABI is required. |
| `RUST_OVERFLOW_CHECKS_DISABLED` | `warning` | `[profile.*]` sets `overflow-checks = false`, disabling integer overflow protection. | Remove `overflow-checks = false` or use explicit `.wrapping_*`/`.saturating_*` arithmetic where wraparound is intended. |
| `RUST_DENY_WARNINGS_IN_SRC` | `error` | Source file sets crate-level `#![deny(warnings)]` or `#![forbid(warnings)]`. | Remove `#![deny(warnings)]` from source files and enforce `-D warnings` in CI or `unsloppy gate` instead. |
| `RUST_ALLOW_OVER_EXPECT` | `warning` | Uses `#[allow(..., reason = "...")]` where `#[expect(..., reason = "...")]` should be used. | Replace `#[allow(lint, reason = "...")]` with `#[expect(lint, reason = "...")]` (supported since Rust 1.81). |
| `RUST_BORROWED_OWNED_PARAM` | `warning` | Function parameter accepts `&String`, `&Vec<T>`, or `&Box<T>` instead of a slice or borrow. | Change `&String` to `&str`, `&Vec<T>` to `&[T]`, and `&Box<T>` to `&T` so deref coercion accepts all callers. |
| `RUST_GLOB_IMPORT` | `warning` | Production code uses a wildcard import (`use module::*;`) outside a documented prelude. | Import the exact items used (`use module::{TypeA, fn_b};`) or restrict globs to `prelude::*` / `super::*` in tests. |
| `RUST_POISON_INTO_INNER` | `error` | Recovers a poisoned `Mutex`/`RwLock` via `.into_inner()`, masking an earlier panic. | Propagate the lock error or reconstruct clean state instead of blindly unwrapping poisoned guards with `.into_inner()`. |
| `RUST_MEM_FORGET` | `warning` | Production code calls `mem::forget(...)`, bypassing `Drop` destructors. | Use `std::mem::ManuallyDrop` with explicit lifetime guarantees or transfer ownership cleanly instead of `mem::forget`. |
| `RUST_UNJUSTIFIED_IGNORE_TEST` | `warning` | Test uses `#[ignore]` without a substantive reason (`#[ignore = "..."]`). | Fix and enable the test, or explain the external constraint in `#[ignore = "Requires live Postgres socket in CI"]` (`>= 12` chars). |
| `RUST_UTF8_BYTE_SLICE` | `warning` | Indexes a `str` or `String` with a non-zero byte range without checking UTF-8 char boundaries. | Use `.get(..n)`, `.chars().take(n)`, or guard the slice explicitly with `.is_char_boundary(...)` or `.is_ascii()`. |
| `RUST_HTTP_CLIENT_NO_TIMEOUT` | `warning` | Constructs `reqwest::Client::new()` or calls `reqwest::get(...)` without explicit timeouts. | Build the client via `reqwest::Client::builder().connect_timeout(...).timeout(...).build()`. |
| `RUST_UNBOUNDED_BODY_TO_BYTES` | `error` | Buffers an HTTP body using `to_bytes(..., usize::MAX)` without a byte limit. | Pass a bounded `MAX_*_BODY_BYTES` constant (e.g. `16 * 1024 * 1024`) to `to_bytes` instead of `usize::MAX`. |
| `RUST_STATIC_MUT` | `error` | Production code declares `static mut`, creating global unsynchronized mutable state. | Replace `static mut` with an immutable `static` holding an `Atomic*`, `OnceLock`/`LazyLock`, or `Mutex`/`RwLock`. |
| `RUST_UNSAFE_FN_NO_SAFETY_DOC` | `error` | Public `unsafe fn` does not document caller preconditions in a `# Safety` rustdoc section. | Add a `/// # Safety` rustdoc section listing every invariant callers must uphold before calling the function. |
| `RUST_PUBLIC_GET_PREFIX` | `warning` | Public library getter method uses a Java/Python-style `get_` prefix (`pub fn get_<field>(&self)`). | Drop the `get_` prefix (e.g. rename `get_timeout(&self)` to `timeout(&self)`) unless wrapping `get_ref`/`get_mut`. |
| `RUST_PUBLIC_WEAK_ERROR` | `warning` | Public library API returns `anyhow::Result`, `Result<_, anyhow::Error>`, or `Result<_, ()>`. | Return a concrete domain error enum implementing `Display` + `std::error::Error` (or `Option<T>` when failure has no details). |
| `RUST_RC_IN_PUBLIC_API` | `warning` | Public library function exposes `Rc<T>` or `RefCell<T>` in its signature. | Accept `&T`/`&mut T`/owned `T` or use thread-safe `Arc`/`Mutex` internally instead of leaking `Rc`/`RefCell` publicly. |
| `RUST_BOX_DYN_ANY` | `warning` | Public function signature exposes `dyn Any`, erasing static types across the API boundary. | Replace `dyn Any` with a typed `enum`, generic `<T: Trait>`, or domain-specific trait object. |
| `RUST_CHECK_THEN_UNWRAP` | `warning` | Checks `.is_some()` or `.is_ok()` in an `if` condition and then calls `.unwrap()`/`.expect()` on the same value. | Use pattern matching (`if let Some(v) = x { ... }` or `let Ok(v) = x else { ... };`) to extract the value safely. |
| `RUST_LOSSY_MAP_ERR` | `warning` | Calls `.map_err(\|_\| ...)` and discards the underlying error value. | Capture the source error (`.map_err(\|source\| MyError::Io { path, source })`) or preserve it in your error variant. |
| `RUST_PROCESS_EXIT_IN_LIB` | `error` | Library crate calls `std::process::exit` / `process::exit` directly. | Return a typed `Result::Err` to the binary entrypoint and exit only from `main`. |
| `RUST_PUB_REF_OWNED_PARAM` | `warning` | Public library function accepts `&String`, `&Vec<T>`, `&PathBuf`, or `&Box<T>` instead of a borrowed slice/path. | Accept `&str`, `&[T]`, `&Path` (or `impl AsRef<Path>`), or `&T` so deref coercion works for all callers. |
| `RUST_PUBLIC_STRING_ERROR` | `warning` | Public library function returns `Result<_, String>` instead of a concrete typed error. | Return a domain error enum implementing `Display` + `std::error::Error` (e.g. via `thiserror`). |
| `RUST_BUILDER_WITH_PREFIX` | `warning` | Public method on a `*Builder` type uses a `with_` prefix instead of field-named setters. | Drop the `with_` prefix on builder setters (reserve `with_*` for inherent constructors on the built type itself). |
| `RUST_CATCH_UNWIND_IN_LIB` | `warning` | Production library code invokes `catch_unwind` for error handling or control flow. | Propagate recoverable failures via `Result` and reserve `catch_unwind` strictly for FFI boundaries. |
| `RUST_SILENT_RESULT_OK` | `warning` | Standalone statement calls `.ok();` and silently discards the resulting `Option` and error. | Propagate with `?`, handle `Err(err)` explicitly, or log the failure instead of calling `.ok();`. |
| `RUST_PUBLIC_RESULT_NO_ERRORS_DOC` | `warning` | Public library function returning `Result<...>` lacks a `# Errors` rustdoc section. | Add a `/// # Errors` section documenting the concrete error conditions. |

---

### 2.3 `GO_*` — Go Safety, Concurrency, UI & Architecture Rules (18)

| Rule ID | Severity | Summary | Fix |
|---|---|---|---|
| `GO_IGNORED_ERROR` | `error` | Production Go code explicitly discards an error or return value with `_ = ...`. | Check the returned error with `if err != nil { return ... }` or handle cleanup failures explicitly. |
| `GO_PROD_PANIC` | `error` | Library package invokes `panic(...)` in production code instead of returning an error. | Return a descriptive `fmt.Errorf(...)` error so callers control retries and shutdown. |
| `GO_BG_CONTEXT_IN_HANDLER` | `warning` | HTTP handler uses `context.Background()` instead of propagating `r.Context()`. | Derive timeouts from `r.Context()` (for example `ctx, cancel := context.WithTimeout(r.Context(), ...)`). |
| `GO_HTTP_DEFAULT_CLIENT` | `error` | Uses `http.Get`, `http.Post`, `http.Head`, or `http.DefaultClient` which have no request timeout. | Create a dedicated `&http.Client{Timeout: 10 * time.Second}` and issue requests via `http.NewRequestWithContext`. |
| `GO_SQL_STRING_CONCAT` | `error` | SQL query string is dynamically assembled with `fmt.Sprintf` or `+` concatenation. | Pass parameterized placeholders (`$1`, `?`) as arguments to `.QueryContext(ctx, query, args...)`. |
| `GO_UNREAD_CMD_PIPE` | `error` | Creates `StdoutPipe()` or `StderrPipe()` with `cmd.Start()` without reading the pipe or calling `Output()`. | Read from the returned pipe before `cmd.Wait()`, or use `cmd.Output()` (stdout) or `cmd.CombinedOutput()`. |
| `GO_DEFER_IN_LOOP` | `warning` | `defer` statement runs inside a `for` loop body. | Extract the loop iteration body into a helper function or close/unlock explicitly at the end of each iteration. |
| `GO_SILENT_RECOVER` | `error` | `recover()` is called without checking or logging its recovered panic value. | Capture `if r := recover(); r != nil { ... }` and log or convert the panic to an explicit error. |
| `GO_UNBOUNDED_EXEC_COMMAND` | `error` | Spawns an external subprocess with `exec.Command(...)` without a context deadline. | Derive a timeout context (`ctx, cancel := context.WithTimeout(...)`) and invoke `exec.CommandContext(ctx, ...)`. |
| `GO_HTTP_CLIENT_NO_TIMEOUT` | `error` | Constructs an `http.Client{...}` literal without setting `Timeout`. | Set an explicit `Timeout` (for example `&http.Client{Timeout: 10 * time.Second}`) or pass a bounded request context. |
| `GO_UNBOUNDED_HTTP_READ` | `warning` | Reads an entire HTTP body with `io.ReadAll(*.Body)` without an `io.LimitReader` cap. | Wrap the body with `io.LimitReader(resp.Body, maxBytes)` before calling `io.ReadAll`. |
| `GO_TIME_AFTER_IN_LOOP` | `warning` | Calls `time.After(...)` inside a `for` loop body. | Allocate one `time.NewTimer(d)` before the loop, `defer t.Stop()`, and reset it explicitly per iteration. |
| `GO_ERRORF_NO_WRAP` | `warning` | Formats an error with `%v`/`%s` in `fmt.Errorf(...)` instead of `%w`. | Use `%w` with the error value (for example `fmt.Errorf("open config: %w", err)`). |
| `GO_OS_EXIT_IN_LIB` | `error` | Non-`main` package calls `os.Exit` or `log.Fatal*`, abruptly terminating the process. | Return a descriptive error to the caller and reserve process exit strictly for `package main`. |
| `GO_TICKER_NO_STOP` | `error` | Creates a local `time.NewTicker(...)` without calling `.Stop()` in the enclosing function. | Add `defer ticker.Stop()` immediately after `time.NewTicker(...)` or store/return the ticker with explicit lifecycle ownership. |
| `GO_ARCH_BOUNDARY` | `error` | Go package import violates component dependency or third-party (`vendor`) allowlist rules in `.go-arch-lint.yml`. | Move shared interfaces/models into an allowed component or declare the approved dependency explicitly in `.go-arch-lint.yml`. |
| `GO_BG_UI_MUTATION` | `error` | Background goroutine mutates a reactive UI signal directly (`.Set(...)` / `.Update(...)`) outside `PostUI(...)`. | Marshal the state update onto the UI thread with `ui.PostUI(func() { signal.Set(value) })`. |
| `GO_VIEW_RENDER_SIGNAL_WRITE` | `error` | Synchronous `.Set(...)` or `.Update(...)` signal write inside a UI render function returning `ui.Node`. | Compute derived display values via `ui.NewMemo` or `s.Dynamic` during render, and move signal writes into event handlers (`OnClick`) or `ui.Watch`. |

---

### 2.4 `TS_*` — TypeScript Safety, Async & Architecture Rules (11)

| Rule ID | Severity | Summary | Fix |
|---|---|---|---|
| `TS_EXPLICIT_ANY` | `error` | Production TypeScript code uses `any` (`: any`, `as any`, or `<any>`), disabling static type checking. | Use `unknown` with runtime narrowing, a specific interface, or generics instead of `any`. |
| `TS_SUPPRESSION_NO_REASON` | `error` | `@ts-ignore`, `@ts-nocheck`, `@ts-expect-error`, or `eslint-disable` has no concrete explanation. | Fix the underlying error, or write `// @ts-expect-error -- <reason >= 12 chars>` or `// eslint-disable-next-line <rule> -- <reason >= 12 chars>`. |
| `TS_EMPTY_CATCH` | `error` | `catch` block swallows an exception silently with an empty `{}` body. | Log, rethrow with context, or explicitly return a typed error result. |
| `TS_HARDCODED_FALLBACK_SECRET` | `error` | Environment secret/token lookup falls back to a hardcoded default string (`\|\| "..."` or `?? "..."`). | Fail closed at startup when required secret environment variables are missing instead of providing a hardcoded fallback. |
| `TS_CONSOLE_IN_PROD` | `warning` | Leftover `console.log` or `console.debug` statement in production TypeScript code. | Remove temporary `console.log`/`console.debug` calls or route diagnostic events through your structured logger. |
| `TS_JSON_DEEP_CLONE` | `warning` | Uses `JSON.parse(JSON.stringify(...))` as a cloning shortcut. | Use built-in `structuredClone(value)` or construct explicit typed copies. |
| `TS_SORT_NO_COMPARATOR` | `warning` | Calls `.sort()` without an explicit comparator function. | Pass a comparator (`items.toSorted((a, b) => a - b)` or `items.slice().sort((a, b) => a - b)` on older runtimes). |
| `TS_ASYNC_NO_AWAIT` | `warning` | `async` function contains zero `await` expressions. | Remove `async` if the function does no asynchronous work, or await the async operation cleanly. |
| `TS_VOIDED_PROMISE` | `warning` | Uses `void someCall(...)` to fire-and-forget a call without `.catch(...)` error handling. | `await` the call or attach `.catch((err) => ...)` to record or handle failures explicitly. |
| `TS_TYPE_LAUNDERING` | `error` | Uses double-cast type laundering (`as unknown as T` or `as any as T`) without a `// SAFETY:` justification. | Validate with a type guard or schema decoder instead of casting, or add `// SAFETY: <reason >= 12 chars>` proving the invariant. |
| `TS_ARCH_BOUNDARY` | `error` | TypeScript module imports a higher layer defined in `ts_layer_order` of `unsloppy.toml` / `deslop.toml`. | Invert the dependency with callbacks/interfaces in the lower layer, or move shared types into a lower layer listed earlier in `ts_layer_order`. |

---

### 2.5 `WIRE_*` — Cross-Language Backend/Frontend Contract Rules (4)

| Rule ID | Severity | Summary | Fix |
|---|---|---|---|
| `WIRE_EXHAUSTIVE_DESTRUCTURE` | `error` | Protocol data-transfer object (DTO) struct destructuring uses wildcard `..`, silently dropping fields across layers. | Destructure every field of DTO types listed in `wire_dto_types` in `unsloppy.toml` / `deslop.toml` explicitly without `..`. |
| `WIRE_STRINGLY_JSON_SCRAPE` | `warning` | Application handler scrapes dynamic JSON via repeated `.get("key").and_then(...)` lookups instead of typed schemas. | Decode wire payloads into a shared typed contract struct rather than poking raw string keys repeatedly. |
| `WIRE_RAW_RPC_CALL` | `error` | Frontend code calls `fetch("/api/...")` outside the configured typed transport client directory. | Route backend API calls through your typed client module inside a directory listed in `wire_client_dirs` in `unsloppy.toml` / `deslop.toml`. |
| `WIRE_ORPHAN_EVENT_TOPIC` | `warning` | Frontend subscribes to a custom backend event topic that is never emitted in backend code. | Verify the exact topic name matches the backend emitter, or remove the stale listener. |

---

## 3. Ingested Companion Rule Families

During `unsloppy check` (and `unsloppy gate`), `unsloppy` collects structured findings from installed companion tools in parallel and merges them into the same `Finding` stream (filtered by `disabled_rules`, `exclude_dirs`, `--lang`, and `--changed`). Set `UNSLOPPY_SKIP_EXTERNAL_FINDINGS=1` to run pure native `D0` only.

### 3.1 `DESLOP_PLEASE_*` (`deslop-please` `v0.3.0+`, `Layer::BuildD1`)

Supports 8 languages (Rust, Go, TypeScript/JS, Python, Swift, Java/Kotlin, C/C++). `disabled_rules` entries matching `DESLOP_PLEASE_*` are forwarded as `--ignore <lint>`, Rust feature/target settings from `unsloppy.toml` are passed automatically, and `.deslop-please.allow` is respected:

| Rule ID | Underlying Lint | Meaning |
|---|---|---|
| `DESLOP_PLEASE_MODULE_CYCLE` | `module-cycle` | Cyclic module imports coupling layers together. |
| `DESLOP_PLEASE_TANGLE` | `tangle` | Densely coupled module cluster with bidirectional dependencies. |
| `DESLOP_PLEASE_FIELD_LEAK` | `field-leak` | Internal struct fields exposed across module boundaries. |
| `DESLOP_PLEASE_SHALLOW_MODULE` | `shallow-module` | Module exposing too many tiny entry points relative to hidden logic. |
| `DESLOP_PLEASE_WIDE_DIRECTORY` | `wide-directory` | Too many sibling files in one flat directory. |
| `DESLOP_PLEASE_LONG_FILE` | `long-file` | Oversized source file mixing unrelated responsibilities. |
| `DESLOP_PLEASE_TIME_IN_TEST` | `time-in-test` | Sleeping or reading wall-clock time in tests. |
| `DESLOP_PLEASE_FIXED_ALLOWED` | `fixed_allowed` | Stale entry in `.deslop-please.allow` that is now fixed (`deslop-please --update-allow .deslop-please.allow`). |

### 3.2 `DESLOPFY_*` (`cargo-deslopfy` `v0.5.0+`, `Layer::BuildD1`)

Runs `cargo deslopfy --format json` (adding `--changed-since HEAD` when `--changed` is passed) in Cargo workspaces:

- **`DESLOPFY_<RULE_CODE>`**: Normalized finding for every `cargo-deslopfy` diagnostic (e.g. `DESLOPFY_SWALLOWED_ERROR`, `DESLOPFY_REDUNDANT_CLONE`).
- **`DESLOPFY_STALE_BASELINE`**: Emitted when `deslopfy-baseline.toml` entries improved (`baseline N -> now M`), reminding you to run `cargo deslopfy baseline`.
- **`DESLOPFY_DISABLED_CORE`**: Emitted when core `cargo-deslopfy` rules are disabled in `deslopfy.toml`, surfacing any recorded `reason`.
- **`DESLOPFY_FILE_ERROR`**: Emitted when `cargo-deslopfy` fails to parse or read a Rust source file.

### 3.3 `ANTISLOP_*` (`anti-slop` `v4.1+`, `Layer::AiAuditA1`)

- **`ANTISLOP_R_01` .. `ANTISLOP_R_40`** & **`ANTISLOP_DELIVERY_GATE`**: Unresolved findings ingested from the latest `anti-slop/audit-*.md` Mode 2 report (skipping `[x]`, `[fixed]`, `[resolved]`, `| pass |`, and strikethrough items). Items marked `[HIGH]`, `HIGH:`, `HARD GATE`, or `[FAIL]` map to `error`; others map to `warning`.
- **`ANTISLOP_R_37`**: Automatically emitted (`warning`) when a UI/web project (detected via `next.config.*`, `vite.config.*`, `astro.config.*`, `svelte.config.*`, `nuxt.config.*`, `tailwind.config.*`, `index.html`, or React/Vue/Svelte/Astro/Solid/Tailwind in `package.json`) lacks `DESIGN.md`, `design.md`, or `docs/DESIGN.md`.
- **`ANTISLOP_AUDIT_READ_ERROR`**: Emitted if `anti-slop/` or its latest audit Markdown file cannot be read.

### 3.4 `TOKENSAVE_*` (`tokensave`, `Layer::StaticD0`)

When `.tokensave/` and `tokensave` exist, `unsloppy` ingests findings from `tokensave quality-diff`, `tokensave verify`, and `tokensave status`:

- **`TOKENSAVE_<CODE>`**: New or worsened regressions from `tokensave quality-diff --json`.
- **`TOKENSAVE_INCOMPLETE_DIFF`**: Branch comparison snapshot was incomplete or stale (`tokensave sync` needed).
- **`TOKENSAVE_INDEX_INTEGRITY`** (`error`) & **`TOKENSAVE_STALE_INDEX`** (`warning`): Database integrity errors or modified/unindexed files reported by `tokensave verify --json`.
- **`TOKENSAVE_CIRCULAR_DEPS`**, **`TOKENSAVE_DEAD_CODE`**, **`TOKENSAVE_LOW_HEALTH`** (composite score `< 6000/10000`), **`TOKENSAVE_EMPTY_INDEX`**: Architectural and index-health diagnostics from `tokensave status --json`.

### 3.5 Rust Ecosystem & Deep Companions (`Layer::BuildD1` / `Layer::RuntimeD2`)

Ingested automatically from cached state files under `.unsloppy/` (or `.deslop/`), or executed live during `unsloppy check` when `UNSLOPPY_DEEP_FINDINGS=1`:

- **`CARGO_AUDIT_<ADVISORY_OR_KIND>`** (from `.unsloppy/cargo-audit.json` or `cargo audit --json`)
- **`CARGO_VET_UNAUDITED_CRATE`** (from `.unsloppy/cargo-vet.json` or `cargo vet --locked --output-format json`)
- **`CARGO_HAKARI_VERIFY_DRIFT`** (from `cargo hakari verify` when `.config/hakari.toml` exists)
- **`CARGO_GEIGER_UNSAFE_USED`** (from `.unsloppy/cargo-geiger.json` or `cargo geiger --output-format Json`)
- **`CARGO_ANNEAL_PROOF_FAILED`**, **`CARGO_ANNEAL_ASSUMED_OBLIGATION`** (from `.unsloppy/cargo-anneal.json` or `cargo anneal verify`)
- **`CARGO_LLVM_COV_LOW_COVERAGE`** (from `.unsloppy/llvm-cov.json` or `cargo llvm-cov --workspace --json --summary-only`, using `rust_min_coverage_lines` or default `80%`)
- **`CARGO_MUTANTS_MISSED_MUTANT`** (from `mutants.out/missed.txt` or `.unsloppy/cargo-mutants-missed.txt`)
- **`CARGO_CAREFUL_UB_OR_PANIC`** (from `.unsloppy/cargo-careful.log`)
- **`RUST_ANYTHING_*` / `RUST_ANYTHING_OBLIGATION_GAP`** (from `.unsloppy/rust-anything.json` or `rust-anything obligations . --check`)
- **`FAST_ANYTHING_*`** (from `.unsloppy/fast-anything.json` or `fast-anything context --json`)

---

## 4. Custom Project Rules (`[[custom_rules]]`)

Define repository-specific forbidden-substring guardrails in `unsloppy.toml` (or legacy `deslop.toml`). Custom rule parsing uses strict field validation (`#[serde(deny_unknown_fields)]`):

```toml
[[custom_rules]]
id = "PROJ_NO_RAW_SQL"
lang = "rust"                     # optional: rust, go, typescript, agnostic (omit to scan all languages)
severity = "error"                # optional: warning (default) or error
forbid = "format!(\"SELECT "      # exact substring matched on non-comment production lines
forbid_any = [                    # optional additional substrings (either `forbid` or `forbid_any` required)
  "format!(\"DELETE ",
  "format!(\"UPDATE ",
]
glob = "crates/**/*.rs"           # optional relative file glob filter
exclude_globs = [                 # optional exclusion globs (also accepts single `exclude_glob`)
  "crates/migrations/**",
]
summary = "Raw SQL string interpolation via format!() detected."
why = "Interpolating values into SQL strings opens SQL injection vulnerabilities and breaks query plan caching."
fix = "Use parameterized bind placeholders (sqlx::query! / rusqlite params![]) instead."
```

Validation rules enforced when loading `[[custom_rules]]`:
- `id`: at least 4 characters using only uppercase ASCII letters, digits, or `_`.
- `forbid` / `forbid_any`: at least one non-empty pattern string.
- `summary`, `why`, and `fix`: all three are required and each must be at least **16 characters** so findings remain self-explanatory.

---

## 5. Human-Only Waivers (`unsloppy waive`, Inline & Project Waivers)

When a static finding has a genuine, verifiable technical invariant that cannot be refactored immediately:

### Project Waivers (`.unsloppy/waivers.json`)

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

### Inline Waivers

Place a comment on the finding line or immediately above it:

```rust
// deslop:allow RUST_CLONE_DENSITY reason="Backtrack snapshot requires owned token buffer before arena cutover"
```

### Governance & Anti-Trivial Validation

- **Minimum justification**: Every waiver reason, `#[expect(..., reason = "...")]`, and `// SAFETY:` comment must be at least **12 characters** and cannot use placeholder words (`ok`, `safe`, `fix`, `todo`, `later`, `temp`, `tmp`, `ignore`, `none`, `wip`, `hack`, `skip`, `na`, `n/a`, `trust me`, `works`, `needed`, `fine`, `test`, `legacy`, `todo:`, `fixme:`, `temporary workaround`, `placeholder`, `document reason`, `fix later`, `remove later`, `will fix`). Violations trigger `CORE_TRIVIAL_WAIVER`, `RUST_TRIVIAL_LINT_REASON`, or `RUST_WEAK_SAFETY_COMMENT`.
- **Expiration & staleness**: Waivers past `expires_on` (`YYYY-MM-DD`) emit `CORE_EXPIRED_WAIVER` (`error`). Waivers matching zero findings or deleted files emit `CORE_STALE_WAIVER` (`warning`). Malformed `.unsloppy/waivers.json` files emit `CORE_INVALID_WAIVER_FILE`.
- **Receipt tainting**: Active waivers are recorded in `receipt.assumptions.project_waivers` and mark verification receipts `TAINTED` until resolved.
- **Human-only enforcement**: Waivers are intentionally **excluded from the MCP server**. Calling `unsloppy_waive` over MCP is blocked and instructs the agent to ask the human operator to run `unsloppy waive` in the CLI.
