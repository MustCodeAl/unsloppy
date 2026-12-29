---
name: rust-review
description: Audit Rust code by priority (Soundness, Errors, API Design, Idioms, Docs/Tests) with concrete rule citations and minimal fixes.
disable-model-invocation: true
---

# Rust Code Review Standard

Produce a prioritized, actionable review report without rewriting unrelated code. Cite `file:line`, the rule violated, why it matters, and the smallest fix.

## 1. Establish Scope & Context First

1. Run `unsloppy ai crate-context` to determine **edition**, **MSRV**, **library vs. application** status, and framework exemptions (for example, Bevy systems take `Res<T>`/`Query` by value and use `bevy::prelude::*`).
2. State clearly at the top whether the target is held to **Library** rules (strict public API, concrete error enums, `# Errors` / `# Panics` / `# Safety` docs) or **Application** rules (simplicity, concrete types, `anyhow`-style context).

## 2. Run Deterministic Checks Before Manual Audit

Run the local checks first so mechanical issues are caught automatically:
```bash
unsloppy check --strict
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 3. Five-Tier Priority Audit

1. **Correctness & Soundness (`Must fix`)**:
   - ANSSI Secure Rust: undocumented `unsafe` (`// SAFETY:`), `mem::transmute`, `mem::uninitialized()` (`RUST_UNINIT_MEMORY`), `mem::forget` (`RUST_MEM_FORGET`), `Box::leak`/`Vec::leak` (`RUST_MEM_LEAK`), unbalanced `into_raw`/`from_raw`, panicking across `extern "C"` FFI, non-`#[repr(C)]`/`Drop` types at FFI boundaries, unjustified `unsafe impl Send/Sync`.
   - Reachable `unwrap()` / `expect()` / `panic!()` / `Drop` panics / unchecked indexing / truncating `as` casts.
   - `MutexGuard` held across `.await`, blocking I/O in `async fn`, poisoned locks recovered via `.into_inner()`.
   - Custom `Ord` disagreeing with `PartialEq` / `Hash`; SQLite `DEFERRED` write transactions under WAL; split CAS+receipt transactions; replay caches conflating retryable vs. deterministic errors; pre-cancel watermark cursor not advanced.
   - `reqwest::Client::new()` / `reqwest::get()` without timeouts; `to_bytes(..., usize::MAX)` unbounded HTTP body buffering; RAII `Drop` guards holding back-references to parent services instead of narrow handles (`Arc<RwLock<_>>` / `watch::Sender`).
    - `RUST_PROCESS_EXIT_IN_LIB`, `RUST_CATCH_UNWIND_IN_LIB` (no `process::exit` or `catch_unwind` control flow in library code).
    - `RUST_SILENT_RESULT_OK` (no standalone `.ok();` silently dropping errors).
2. **Error Handling (`Must fix` / `Should fix`)**:
   - Library public APIs returning `String` (`RUST_PUBLIC_STRING_ERROR`), `()`, `Box<dyn Error>`, or `anyhow::Error` (`RUST_PUBLIC_WEAK_ERROR`) instead of a typed error enum implementing `Display` + `std::error::Error`.
   - Swallowed errors (`let _ = ...`), `map_err(|_| ...)` dropping context, or bare error strings lacking file/input details.
3. **API Design (`Should fix`, strict for libraries)**:
   - `&String` / `&Vec<T>` / `&PathBuf` / `&Box<T>` parameters (`RUST_PUB_REF_OWNED_PARAM`) instead of `&str` / `&[T]` / `&Path` / `&T`.
   - Separate `*Builder` setters with `with_*` prefixes (`RUST_BUILDER_WITH_PREFIX`) instead of field-named setters.
   - Raw `bool` parameters instead of two-variant enums; `Rc`/`Arc`/`RefCell` leaked into public signatures.
   - Missing `Debug`, `Display`, `Default` alongside `new()`, `#[non_exhaustive]` on public cross-crate enums, or `#[must_use]` on pure functions.
   - Wrong abstraction boundaries: shared helpers or traits that encode a business process or call order (instead of a contract, stateless primitive, thin I/O shell, or global invariant), or helpers steered by `bool`/`mode` flags. Apply the co-change test from `ai/principles.md` §8: extract only code that must change together; keep coincidental duplication.
4. **Idioms & Clarity (`Consider`)**:
   - Gratuitous `.clone()`, non-prelude wildcard imports (`use foo::*;`), `HashMap` iteration order leaking into deterministic output or tests, `#![deny(warnings)]` in source, `#[allow]` used where `#[expect]` fits.
5. **Documentation & Tests (`Should fix` / `Consider`)**:
   - Public library items missing docs or `# Errors` / `# Panics` / `# Safety` sections (enforced via drop-in `[lints.clippy]` + `clippy.toml`); doc examples using `.unwrap()` instead of `?`; bare `#[ignore]` without a substantive reason; missing **Able to fail** tests.
   - Microsoft Rust Engineering Practices: `Cargo.lock` checked with `--locked` for binaries/workspaces, `CARGO_ENCODED_RUSTFLAGS` instead of `RUSTFLAGS` in CI, `SOURCE_DATE_EPOCH` in `build.rs`, feature-matrix verification (`--no-default-features` / `cargo hack`), `[profile.dev.package."*"] opt-level = 2`, `cargo-audit`/`cargo-deny`/`cargo-vet`/`cargo-geiger`/`cargo-careful`/`miri`.

## 4. Required Report Format

Group repeated occurrences into one finding, respect documented intent, and always include a **What's already good** section:

```markdown
# Rust Review: <target>
<Scope, library vs. application, edition/MSRV, and tools run.>

## Must fix
### 1. <Title> (`path/file.rs:line`)
**Rule:** <unsloppy rule ID, clippy lint, or API Guideline code>
**Problem:** <1-2 sentences explaining concrete failure mode>
**Fix:** <minimal diff>

## Should fix
## Consider
## What's already good
- <2-4 concrete strengths observed>
```
