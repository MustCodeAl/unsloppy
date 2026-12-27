---
trigger: glob
globs: "**/*.rs, **/Cargo.toml"
description: Enforce unsloppy Rust soundness, API ergonomics, workspace layering, crate-context lookup, and clean error handling.
---

# Rust Guardrails (`unsloppy`)

- Read `.unsloppy/crate-context.md` (or run `unsloppy ai crate-context --write`) before adding dependencies or editing crate boundaries so you match the repo's exact edition, MSRV, enabled features, and `crate_order`.
- Follow BeautifulRust rules (`66` native `RUST_*` checks): zero `unwrap()`/`expect()`/`panic!()`/`todo!()`/`unsafe` in library code, semantic enums over raw `bool` params, preserved error sources (`thiserror`, never `Result<_, String>` or `Box<dyn Error>` in libs), `Debug` on public types (redacted for secrets), `#[expect(lint, reason = "...")]` over `#[allow]`, no blocking I/O in `async fn` or `Drop`.
- Keep production Rust source files cohesive (`<= 500` lines) and respect lower-triangular crate dependencies (`unsloppy dsm`).
- Prefer `mbx` (`mr-boxington`) in multi-worktree/swarm Rust sessions to avoid Cargo target lock contention.
