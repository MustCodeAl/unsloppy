---
trigger: glob
globs: "**/*.rs, **/Cargo.toml"
description: Enforce unsloppy Rust soundness, API ergonomics, workspace layering, crate-context lookup, and clean error handling.
---

# Rust Guardrails (`unsloppy`)

- Read `.unsloppy/crate-context.md` (or run `unsloppy ai crate-context --write`) before adding dependencies or editing crate boundaries so you match the repo's exact edition, MSRV, enabled features, and `crate_order`.
- Apply BeautifulRust (`rust-best-practices`, `rust-review`, `rust-port`, `references/bevy.md`), ANSSI Secure Rust Guidelines (`MEM-LEAK`, `MEM-UNINIT`, `MEM-FORGET`, `FFI-*`, `LANG-ARITH`, `LANG-SYNC-TRAITS`), and Microsoft Rust Engineering Practices (`CARGO_ENCODED_RUSTFLAGS`, `SOURCE_DATE_EPOCH`, `--locked`, `cargo hack`, `cargo-careful`/`miri`/`cargo-llvm-cov`/`cargo-geiger`/`cargo-vet`/`cargo-audit`/`cargo-deny`), enforced jointly by `53` native non-Clippy `RUST_*` checks and drop-in `[lints.rust]`/`[lints.clippy]` + `clippy.toml` (`edition = "2024"`, `max-fn-params-bools = 0`).
- Keep production Rust source files cohesive (`<= 500` lines) and respect lower-triangular crate dependencies (`unsloppy dsm`).
- Prefer `mbx` (`mr-boxington`) in multi-worktree/swarm Rust sessions to avoid Cargo target lock contention.
