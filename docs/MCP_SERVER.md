# MCP Server & 46-Client Multi-Agent Reference

`unsloppy` ships a stdio **Model Context Protocol (MCP)** server (`unsloppy mcp` / `unsloppy mcp serve`) built on **`rmcp` `3.14`** (`#[tool_router]`, `#[prompt_router]`, and `schemars`-generated `inputSchema`/`outputSchema`). It advertises `tools` and `prompts` capabilities, MCP tool annotations (`readOnlyHint`, `destructiveHint`, `idempotentHint`), `structuredContent`, **15 `unsloppy_*` verification/architecture/setup tools**, and **6 guided prompts**.

Client discovery, registration, drift detection, and snippet generation are powered by **[`mcp-dock-lib-rs`](https://crates.io/crates/mcp-dock-lib-rs) `0.4.3`** across **46 verified AI clients**.

---

## 1. Supported AI Clients (`mcp-dock-lib-rs` `0.4.3`, 46 Clients)

`unsloppy mcp install --provider all` and `unsloppy mcp status` auto-detect installed configurations across all 46 native client targets in `mcp-dock-lib-rs` `0.4.3`:

| Category | Count | Supported Clients |
|---|---|---|
| **IDEs** | 10 | Google Antigravity, Cursor, VS Code, VS Code Insiders, Visual Studio, JetBrains (Junie / AI Assistant), Windsurf, Android Studio, Trae, Trae CN |
| **Editors & Neovim** | 2 | Zed, MCPHub (`mcphub.nvim`) |
| **IDE Extensions** | 4 | Augment Code, Cline, Kilo, Roo Code |
| **Terminals** | 2 | Warp, oterm |
| **CLIs** | 21 | Claude Code, OpenAI Codex, Gemini CLI, Copilot CLI, Amazon Q Developer, Amp, Droid, Block Goose, Grok, Hermes, Kimi, Kiro, OMP, OpenClaw, OpenCode, Pi, Plank, Qwen Code, Mistral Vibe, Charmbracelet Crush, Atlassian Rovo Dev |
| **Desktop Apps & Launchers** | 7 | Claude Desktop, Raycast, AnythingLLM Desktop, Chatbox, 5ire, Jan, LM Studio |

Config writes are atomic with backup protection, preserve TOML/YAML comments, and refuse to silently strip JSONC comments.

---

## 2. CLI Commands (`unsloppy mcp`) & `tokensave` Pairing

```bash
# 1. Start the rmcp 3.14 stdio JSON-RPC 2.0 server (`serve` is the default subcommand)
unsloppy mcp
unsloppy mcp serve

# 2. Print ready-to-paste client configs (Antigravity, Claude Code, Codex, Cursor,
#    JetBrains, MCPHub Neovim, Raycast, VS Code, Windsurf, Zed)
unsloppy mcp print --client all
unsloppy mcp print --client antigravity --with-tokensave

# 3. Auto-detect and preview or install across clients
unsloppy mcp install --provider all --dry-run
unsloppy mcp install --provider all --scope user
unsloppy mcp install --provider antigravity --scope project   # .agents/mcp_config.json
unsloppy mcp install --provider antigravity --scope user      # ~/.gemini/config/mcp_config.json
unsloppy mcp install --provider cursor --scope project
unsloppy mcp install --provider claude --scope project
unsloppy mcp install --provider codex

# 4. Inspect registration state (registered / drifted / not-registered) + tokensave index status
unsloppy mcp status
unsloppy mcp status --json

# 5. Remove registrations cleanly
unsloppy mcp uninstall --provider all --scope user --dry-run
unsloppy mcp uninstall --provider all --scope user
```

### Pairing with `tokensave`

Passing `--with-tokensave` to `unsloppy mcp print` bundles both `unsloppy` (`unsloppy mcp`) and `tokensave` (`tokensave serve`) in one configuration block. `unsloppy mcp status` also probes whether `tokensave` is installed on `PATH` and whether `.tokensave/` is initialized (`ready`, `unindexed`, or `not-installed`).

- **Use `tokensave` first** for semantic code navigation (`tokensave_context`, `tokensave_search`, `tokensave_callers`, `tokensave_impact`, `tokensave_read`) instead of raw whole-file reads.
- **Use `unsloppy` after edits** for sub-second `D0` static + companion verification (`unsloppy_check`), staged compiler/test gates (`unsloppy_gate`), DSM checks (`unsloppy_dsm`), and offline crate API lookup (`unsloppy_crate_context`).

---

## 3. Exposed MCP Tools (All 15 Tools)

Every tool runs on a blocking worker pool (`tokio::task::spawn_blocking`) and returns both human-readable text in `content[0].text` and typed JSON in `structuredContent`.

### Summary & Annotations Matrix

| Tool | `readOnlyHint` | `destructiveHint` | `idempotentHint` | Purpose |
|---|---|---|---|---|
| `unsloppy_doctor` | `true` | `false` | `true` | Probe toolchains, companions, `mbx`/kache/worktree setup, and `RUSTC_WRAPPER` conflicts. |
| `unsloppy_check` | `true` | `false` | `true` | Sub-second `D0` static checks + companion findings with filtering, grouping, and token shaping. |
| `unsloppy_gate` | `false` | `false` | `true` | Run `D0` + `D1`/`D2` verification gate and optionally write a receipt file. |
| `unsloppy_inspect` | `true` | `false` | `true` | Inspect a single receipt or diff `base` vs. `head` receipts for regressions. |
| `unsloppy_deps` | `true` | `false` | `true` | Audit `Cargo.lock` & workspace `Cargo.toml` for duplicates, git deps, native TLS, and features. |
| `unsloppy_ai_sync` | `false` | `false` | `true` | Generate or drift-check Antigravity, Claude Code, Codex, and Cursor plugin files. |
| `unsloppy_review_copy` | `true` | `false` | `true` | Generate the complete blinded copy-clarity review packet (`help` + `rules` + `skills`). |
| `unsloppy_selftest` | `true` | `false` | `true` | Run live planted-defect fixtures to prove rules and receipt diffs catch real bugs. |
| `unsloppy_crate_context` | `false` | `false` | `true` | Inspect edition/MSRV/deps or a single crate's `pub` API offline; optionally write `.unsloppy/crate-context.md`. |
| `unsloppy_dsm` | `true` | `false` | `true` | Render workspace DSM, crate coupling metrics (`Ca`/`Ce`/instability), and upper-triangular violations. |
| `unsloppy_timings` | `true` | `false` | `true` | Parse `cargo build --timings` HTML reports and highlight duplicate versions. |
| `unsloppy_rules` | `true` | `false` | `true` | Search or list the deterministic rule catalog by `lang` or `query`. |
| `unsloppy_init` | `false` | `false` | `true` | Preview (`apply: false` default) or write starter `clippy.toml`, `deny.toml`, `unsloppy.toml`, and hooks. |
| `unsloppy_hooks_install` | `false` | `false` | `true` | Preview (`apply: false` default) or install hooks for `claude`, `codex`, `cursor`, `antigravity`, `git`, or `all`. |
| `unsloppy_batch_script` | `true` | `false` | `true` | Generate a runnable, wave-ordered, atomic batch-fix script (`python`, `node`, `shell`) or file-disjoint swarm `prompt` with safe mechanical auto-transforms. |

---

### Detailed Tool Reference

#### 3.1 `unsloppy_doctor`
- **Input (`CwdParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
- **Output (`DoctorOutputSchema`)**:
  - `blocking: bool` — `true` (and `isError: true`) if any check has `ProbeLevel::Blocking`.
  - `checks: Vec<Value>` — Array of probe records (`name`, `level`, `observation`, `action`).

#### 3.2 `unsloppy_check`
- **Input (`CheckParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
  - `lang: Option<String>` — Language filter: `rust`, `go`, `typescript` (`ts`), or `wire`.
  - `changed: bool` — Scan only uncommitted/untracked git files (default: `false`).
  - `strict: bool` — Treat warnings as errors when setting `isError` (default: `false`).
  - `summary_only: bool` — Return counts and score only without per-finding details (default: `false`).
  - `format: Option<String>` — Text format: `human` (default), `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, or `github`.
  - `verbosity: Option<String>` — Detail level: `quiet`, `normal` (default), or `verbose`.
  - `group_by: Option<String>` — Organize by: `type`, `file` (default), `directory`, `workspace`, `tool`, `severity`, `language`, `complexity`, `stage`, `certainty`, `false-positive`, `priority`, or `rule`.
  - `fields: Vec<String> | String` — Comma-separated string or JSON array of finding keys to retain (token-shaped output).
  - `sections: Vec<String> | String` — Comma-separated string or JSON array of top-level JSON sections to keep.
  - `rule: Option<String>` — Exact rule ID filter (case-insensitive).
  - `file: Option<String>` — File path substring filter.
  - `directory: Option<String>` — Directory prefix filter.
  - `workspace: Option<String>` — Workspace/crate/package filter.
  - `tool: Option<String>` — Tool filter: `unsloppy`, `tokensave`, `deslopfy`, `deslop-please`, `antislop`, or `custom-rule`.
  - `severity: Option<String>` — Severity filter: `error` or `warning`.
  - `type: Option<String>` — Category (`finding_type`): `security`, `waiver`, `architecture`, `complexity`, `reliability`, `dead-code`, or `hygiene`.
  - `complexity: Option<String>` — Fix complexity: `trivial`, `moderate`, or `structural`.
  - `stage: Option<String>` — Pipeline stage: `pre-commit`, `post-build`, `pre-pr`, or `review`.
  - `certainty: Option<String>` — Confidence: `high`, `medium`, or `low`.
  - `false_positives: Option<String>` — Policy: `include` (default), `only`, or `exclude`.
  - `max_findings: Option<usize>` — Maximum findings before truncating (default: `50`).
- **Output (`CheckOutputSchema`, shaped by `sections` / `verbosity`)**:
  - `errors: usize`, `warnings: usize`, `score: u32`, `truncated: bool`
  - `facets: Map<String, Value>`, `organized: Map<String, Value>`, `findings: Vec<Value>`, `by_file: Vec<Value>`, `batch_hints: Vec<Value>`, `concurrency_plan: Map<String, Value>`
  - Also includes `files_scanned`, `waived_count`, `total_findings`, `shown_findings`, and `verbosity` when unshaped.

#### 3.3 `unsloppy_gate`
- **Input (`GateParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
  - `phase: Option<String>` — Verification phase: `pre-commit`, `post-build` (default), or `pre-pr`. (`init` is rejected with guidance to call `unsloppy_doctor`.)
  - `lang: Option<String>` — Optional language filter: `rust`, `go`, `typescript`, `ts`, or `wire`.
  - `strict: bool` — Fail (`isError: true`) on warnings or `degraded` steps when optional tools are missing (default: `false`).
  - `receipt: Option<String>` — Optional relative path to write verification receipt JSON atomically.
  - `with: Vec<String> | String` — Comma-separated string or array of deep Rust tools (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `anneal`, `hakari`, `vet`, `rust-anything`, `fast-anything`, `all`).
- **Output (`GateOutputSchema`)**:
  - Full `VerificationReceipt` JSON including `status`, `tainted`, `verified_steps`, `failed_steps`, `degraded_steps`, `skipped_steps`, `taint_reasons`, `assumptions`, `audit`, `tests`, `toolchain_versions`, and `lockfile_hashes`.

#### 3.4 `unsloppy_inspect`
- **Input (`InspectParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
  - `receipt: Option<String>` — Single receipt path to inspect (default: `.unsloppy/receipt.json` with fallback to `.deslop/receipt.json`).
  - `base: Option<String>` — Base receipt path for diffing (must be provided together with `head`).
  - `head: Option<String>` — Head receipt path for diffing (must be provided together with `base`).
- **Output (`InspectOutputSchema`)**:
  - `mode: String` (`"single"` or `"diff"`), plus `receipt` (when single) or `regressed: bool` + `diff` object (when diffing; sets `isError: true` if `regressed`).

#### 3.5 `unsloppy_deps`
- **Input (`CwdParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
- **Output (`DepsOutputSchema`)**:
  - `total_packages: usize`, `duplicate_crates: Map<String, Value>`, `native_tls_crates: Vec<Value>`, `git_crates: Vec<Value>`, `declared_features: Map<String, Value>`.

#### 3.6 `unsloppy_ai_sync`
- **Input (`AiSyncParams`)**:
  - `cwd: Option<String>` — Target directory path (default: `"."`).
  - `check: bool` — Drift-check read-only without writing files (default: `false`).
- **Output (`AiSyncOutputSchema`)**:
  - `in_sync: bool` (`isError: true` if `!in_sync`), `total_files: usize`, `drifted: Vec<String>` (plus `written`, `unchanged`).

#### 3.7 `unsloppy_review_copy`
- **Input (`EmptyParams`)**: `{}` (no parameters).
- **Output (`ReviewCopyOutputSchema`)**:
  - `packet_markdown: String` — Complete blinded self-explanatory copy review packet (`help` + `rules` + `principles` + `skills`).

#### 3.8 `unsloppy_selftest`
- **Input (`SelftestParams`)**:
  - `keep: bool` — Preserve temporary scratch fixtures on disk for manual inspection (default: `false`).
- **Output (`SelftestOutputSchema`)**:
  - `passed: bool` (`isError: true` if `!passed`), `total: usize`, `caught: usize`, `failed: usize`, `rows: Vec<Value>` (plus `scratch_dir` if `keep: true`).

#### 3.9 `unsloppy_crate_context`
- **Input (`CrateContextParams`)**:
  - `cwd: Option<String>` — Rust repository directory path (default: `"."`).
  - `crate_name: Option<String>` — Optional crate package name to inspect its `pub` API offline from workspace or `$CARGO_HOME`.
  - `write: bool` — Write rendered project context atomically to `.unsloppy/crate-context.md` (default: `false`).
- **Output (`CrateContextOutputSchema` / `LocalCrateApi`)**:
  - Project mode: `markdown`, `edition`, `rust_version`, `toolchain_channel`, `resolver`, `workspace_crate_count`, `direct_dep_count`, `matched_families`, optional `written_path`.
  - Crate-inspection mode (`crate_name` set): `name`, `version`, `source_root`, `description`, `features`, `doc_summary`, `pub_item_count`, `pub_items`.

#### 3.10 `unsloppy_dsm`
- **Input (`CwdParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
- **Output (`DsmOutputSchema`)**:
  - `order: Vec<String>`, `upper_violations: Vec<Value>` (`isError: true` if non-empty), `metrics: Vec<Value>` (`name`, `fan_in`, `fan_out`, `instability_milli`).

#### 3.11 `unsloppy_timings`
- **Input (`TimingsParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
  - `file: Option<String>` — Optional explicit path to `cargo-timing*.html`.
- **Output (`TimingsOutputSchema`)**:
  - `source_file: String`, `slowest_units: Vec<Value>` (`name`, `target`, `duration_ms`, `is_duplicate_in_lock`).

#### 3.12 `unsloppy_rules`
- **Input (`RulesParams`)**:
  - `lang: Option<String>` — Optional filter: `rust`, `go`, `typescript`, `ts`, `wire`, or `agnostic`.
  - `query: Option<String>` — Optional case-insensitive keyword filter across rule IDs, summaries, rationales, and fixes.
- **Output (`RulesOutputSchema`)**:
  - `total: usize`, `rules: Vec<Value>` (`id`, `lang`, `layer`, `severity`, `summary`, `why`, `fix`).

#### 3.13 `unsloppy_init`
- **Input (`InitParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
  - `apply: bool` — Write missing starter config files atomically (default: `false`, dry-run preview).
- **Output (`InitOutputSchema`)**:
  - `mode: String` (`"dry-run"` or `"apply"`), `actions: Vec<Value>` (`path`, `disposition`, `purpose`).

#### 3.14 `unsloppy_hooks_install`
- **Input (`HooksInstallParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
  - `provider: Option<String>` — Target client: `claude`, `codex`, `cursor`, `antigravity`, `git`, or `all` (default: `"all"`).
  - `apply: bool` — Write hook config changes atomically (default: `false`, dry-run preview).
- **Output (`HooksInstallOutputSchema`)**:
  - `dry_run: bool`, `actions: Vec<Value>` (`provider`, `path`, `status`, `detail`).

#### 3.15 `unsloppy_batch_script`
- **Input (`BatchScriptParams`)**:
  - `cwd: Option<String>` — Repository directory path (default: `"."`).
  - `lang: Option<String>` — Optional language filter (`rust`, `go`, `typescript`/`ts`, or `wire`).
  - `changed: bool` — Scan only uncommitted/untracked files (default: `false`).
  - `format: Option<String>` — Target format: `python` (default), `node`, `shell`, or `prompt`.
  - `scope: Option<String>` — Rule inclusion scope: `all` (default), `mechanical-only`, or `blockers-only`.
  - `rules: Vec<String> | String` — Optional rule ID allow-list.
  - `include_false_positives: bool` — Include findings flagged as likely false positives (default: `false`).
  - `verify_cmd: Option<String>` — Optional post-edit verification command override.
- **Output (`BatchScriptOutputSchema`)**:
  - `format`, `filename`, `included_groups`, `included_findings`, `mechanical_groups`, `contextual_groups`, `excluded_false_positives`, `verify_cmd`, `content`.

---

## 4. Why Waivers Are Blocked Over MCP

Waivers are a **human-only governance decision**. Neither `list_tools` exposes `unsloppy_waive`, nor does `call_tool` allow it — invoking `unsloppy_waive` directly is intercepted in `ServerHandler::call_tool` and `execute_tool`, returning `isError: true`:

> *"Waivers are a human-only governance decision and cannot be recorded via MCP. Ask the operator to review the finding and run `unsloppy waive <RULE_ID> --reason \"<invariant>\"` in the CLI."*

This guarantees an autonomous coding agent can never silently waive away its own failing checks.

---

## 5. Guided MCP Prompts (All 6 Prompts)

Clients supporting `prompts/list` and `prompts/get` can invoke any of these 6 guided prompts. Every prompt accepts an optional `target` argument (`PromptTargetParams`: file, crate, module, compiler error such as `E0382`, or review scope) and injects the canonical skill markdown from `ai/skills/`:

| Prompt Name | Underlying Skill | Purpose |
|---|---|---|
| `rust_best_practices` | `rust-metacognition` | Apply idiomatic Rust best practices (ownership, error design, zero borrow-checker clones, zero raw bools, `#[expect]`). |
| `rust_metacognition` | `rust-metacognition` | Reason across Domain, Design, and Mechanics layers before editing Rust or adding `.clone()`. |
| `rust_review` | `rust-review` | Audit Rust code by priority (Soundness, Errors, API, Idioms, Docs/Tests) with concrete rule citations. |
| `rust_port` | `rust-port` | Migrate C/C++/Python/Go/JS/TS modules to idiomatic Rust with behavioral-parity tests and `PORTING.md`. |
| `deletion_first_audit` | `deletion-first-audit` | Identify dead code, redundant abstractions, and over-engineered knobs to delete before refactoring. |
| `copy_clarity_review` | `copy-clarity-review` | Review CLI help, diagnostics, and skills for first-read self-explanatory clarity. |
