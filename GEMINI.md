# GEMINI.md

Primary repository instructions for Antigravity (`unsloppy`, Rust `1.101`, `edition = "2024"`, `MIT OR Apache-2.0`).

## Architecture

15-crate lower-triangular workspace under `crates/`: `schema`, `sys`, `scan`, `policy`, `store`, `lang-rust`, `lang-go`, `lang-ts`, `lang-wire`, `report`, `harnesses`, `engine`, `unsloppy` (programmatic library), `mcp` (rmcp stdio server), and `cli` (`unsloppy` binary).

## Workflow

- **Mise tasks first**: Check `mise tasks ls` / `mise.toml` and run `rtk mise run <task>` (`mise run pre-commit`, `mise run ci`) instead of raw script invocations. Register any new reusable project script under `scripts/` or `tools/` as a `[tasks.<name>]` in `mise.toml`.
- **Tests**: Always use `rtk cargo nextest run --workspace` (reserve `cargo test --doc` strictly for doctests).
- **Tool priority**: Use TokenSave MCP (`tokensave_read`, `tokensave_search_batch`, `tokensave_multi_str_replace`, `tokensave_diagnose`) over whole-file reads or shell search.
- **Rust quality**: Keep `#![forbid(unsafe_code)]`, zero bare `.unwrap()` (even in tests; use `.expect("reason")` or `?`), no `#[allow]` or shortcut `#[expect]`, and pass `rtk cargo clippy --workspace --all-targets --all-features -- -D warnings` plus `rtk cargo run -- check --strict`.
- **Git**: Single-concern conventional commits without AI trailers. Never stage `.unsloppy/` or force-push.
