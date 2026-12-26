# `unsloppy`
- **Version:** 0.7.0

Catches AI-generated shortcuts, API guideline regressions, missing error handling, concurrency hazards, and fake verification passes before they land in git history. Orchestrates deslop-please (v0.3.0+), cargo-deslopfy (v0.5.0+), anti-slop, tokensave, and native BeautifulRust + Rust API Guidelines checks under one CLI and rmcp 3.14 server.


- **Usage:** `unsloppy [--color <COLOR>] [SUBCOMMAND]`

## Global Flags
- **`--color <COLOR>`** — Control terminal ANSI color output (honors NO_COLOR / CLICOLOR / TTY).

  **Choices:** `auto`, `always`, `never`

  **Environment Variable:** `UNSLOPPY_COLOR`

## Flags
- **`-h --help`** — Print help
- **`-V --version`** — Print version

## `unsloppy doctor`

- **Usage:** `unsloppy doctor [--cwd <CWD>] [--json]`

Diagnose local toolchains, companions (`deslop-please`, `deslopfy`, `anti-slop`), `tokensave`, and build-cache conflicts.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--json`** — Emit machine-readable JSON output.
- **`-h --help`** — Print help

## `unsloppy init`

- **Usage:** `unsloppy init [FLAGS]`
- **Effect:** modifies state

Preview or create starter `clippy.toml`, `deny.toml`, `unsloppy.toml`, and hooks.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--apply`** — Write missing config files and hook scripts atomically.
- **`--dry-run`** — Preview planned changes without modifying disk (default).
- **`--json`** — Emit JSON action plan.
- **`-h --help`** — Print help

### Examples

Write starter guardrails and hooks atomically

```
unsloppy init --apply
```

## `unsloppy install`

- **Usage:** `unsloppy install [FLAGS]`
- **Effect:** modifies state

Install `unsloppy` via `mise`, Cargo (system `rustc`), or release archive, plus optional hooks and MCP setup.

### Flags
- **`--cwd <CWD>`** — Target repository directory for optional `--hooks` (default: `.`).

  **Default:** `.`
- **`--method <METHOD>`** — Installation method.

  **Choices:** `auto`, `mise`, `cargo`, `archive`

  **Default:** `auto`
- **`--version <VERSION>`** — Specific release version or tag (e.g. `v0.6.0`).
- **`--hooks`** — Also install verification hooks for detected AI clients and git.
- **`--mcp`** — Also register the `unsloppy` MCP server across supported clients.
- **`--all`** — Shorthand for `--hooks --mcp`.
- **`--dry-run`** — Preview planned steps without modifying the machine.
- **`--json`** — Emit structured JSON report.
- **`-h --help`** — Print help

### Examples

Install binary, agent/git hooks, and MCP registrations in one step

```
unsloppy install --all
```

## `unsloppy upgrade`

- **Usage:** `unsloppy upgrade [FLAGS]`
- **Aliases:** `update`
- **Effect:** modifies state

Check for updates or upgrade `unsloppy` to the latest release (alias: `update`).

### Flags
- **`--cwd <CWD>`** — Working directory for update checks (default: `.`).

  **Default:** `.`
- **`--method <METHOD>`** — Override auto-detected install method.

  **Choices:** `auto`, `mise`, `cargo`, `archive`

  **Default:** `auto`
- **`--version <VERSION>`** — Target release version or tag (defaults to latest GitHub release).
- **`--check`** — Check for updates without installing.
- **`--force`** — Reinstall even when already at the target version.
- **`--dry-run`** — Preview planned upgrade commands without running them.
- **`--json`** — Emit structured JSON report.
- **`-h --help`** — Print help

### Examples

Check if a newer unsloppy release is available

```
unsloppy upgrade --check
```

## `unsloppy uninstall`

- **Usage:** `unsloppy uninstall [FLAGS]`
- **Effect:** destructive — may delete or irreversibly overwrite

Uninstall `unsloppy` and optionally remove user-scope MCP registrations.

### Flags
- **`--cwd <CWD>`** — Working directory (default: `.`).

  **Default:** `.`
- **`--method <METHOD>`** — Override auto-detected install method.

  **Choices:** `auto`, `mise`, `cargo`, `archive`

  **Default:** `auto`
- **`--mcp`** — Also remove `unsloppy` MCP registrations (user scope).
- **`--all`** — Remove binary and all user-scope MCP registrations.
- **`--dry-run`** — Preview planned removal without modifying disk.
- **`--json`** — Emit structured JSON report.
- **`-h --help`** — Print help

### Examples

Preview what uninstall would remove

```
unsloppy uninstall --dry-run
```

## `unsloppy config`

- **Usage:** `unsloppy config [--cwd <CWD>] [--json]`

Show the resolved layered configuration (`global < mise < project < local < env`).

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--json`** — Emit machine-readable JSON output.
- **`-h --help`** — Print help

## `unsloppy check`

- **Usage:** `unsloppy check [FLAGS]`
- **Effect:** read-only

Run sub-second static D0 checks and companion findings without compiling or invoking AI.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--changed`** — Scan only files changed/untracked in git (plus manifests).
- **`--strict`** — Treat warnings (not only errors) as a failing exit code (2).
- **`--lang <LANG>`** — Filter to a specific language pack.

  **Choices:** `rust`, `go`, `typescript`, `wire`, `ts`
- **`--format <FORMAT>`** — Output format (mutually exclusive with shorthand format flags).

  **Choices:** `human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`, `markdown`
- **`--json`** — Shorthand for `--format json`.
- **`--jsonl`** — Shorthand for `--format jsonl` (1 JSON finding per line).
- **`--md`** — Shorthand for `--format md` (grouped Markdown tables).
- **`--tsv`** — Shorthand for `--format tsv` (token-efficient tab-separated values).
- **`--compact`** — Shorthand for `--format compact` (ultra-dense pipe-delimited records).
- **`--sarif`** — Shorthand for `--format sarif`.
- **`--github`** — Shorthand for `--format github`.
- **`-o --out <OUT>`** — Write rendered output atomically to a file (auto-infers format from extension when `--format` is omitted).
- **`--group-by <GROUP_BY>`** — Organize findings by dimension.

  **Choices:** `type`, `file`, `directory`, `workspace`, `tool`, `severity`, `language`, `complexity`, `stage`, `certainty`, `false-positive`, `priority`, `rule`
- **`-q --quiet`** — Short/quiet token-saving output (1 line per finding; minimal JSON keys).
- **`-v --verbose`** — Verbose diagnostic output (includes Why, Code snippets, full facets, FP notes, concurrency summary).
- **`--fields <FIELDS>`** — Comma-separated JSON finding fields to emit (e.g. `rule_id,file,line,fix,certainty`).
- **`--sections <SECTIONS>`** — Comma-separated top-level JSON sections to emit (e.g. `summary,facets,organized,findings`).
- **`--rule <RULE>`** — Filter to an exact rule ID (case-insensitive).
- **`--file <FILE>`** — Filter to files whose path contains this substring.
- **`--directory <DIRECTORY>`** — Filter to files inside this directory prefix.
- **`--workspace <WORKSPACE>`** — Filter to a workspace member / crate / package root (e.g. `crates/api`).
- **`--tool <TOOL>`** — Filter by analyzer/tool.

  **Choices:** `unsloppy`, `tokensave`, `deslopfy`, `deslop-please`, `antislop`, `custom-rule`
- **`--severity <SEVERITY>`** — Filter by severity.

  **Choices:** `error`, `warning`
- **`--type <TYPE>`** — Filter by semantic finding type.

  **Choices:** `security`, `waiver`, `architecture`, `complexity`, `reliability`, `dead-code`, `hygiene`
- **`--complexity <COMPLEXITY>`** — Filter by fix complexity.

  **Choices:** `trivial`, `moderate`, `structural`
- **`--stage <STAGE>`** — Filter by pipeline stage.

  **Choices:** `pre-commit`, `post-build`, `pre-pr`, `review`
- **`--certainty <CERTAINTY>`** — Filter by certainty.

  **Choices:** `high`, `medium`, `low`
- **`--false-positives <FALSE_POSITIVES>`** — Possible false-positive policy.

  **Choices:** `include`, `only`, `exclude`
- **`-h --help`** — Print help

### Exit Status

| Code | Meaning |
| ---- | ------- |
| `0` | all static checks passed |
| `2` | static errors or strict warnings detected |

### Examples

Verify only changed files strictly

```
unsloppy check --changed --strict
```

## `unsloppy pre-commit`

- **Usage:** `unsloppy pre-commit [FLAGS]`
- **Effect:** read-only

Lifecycle shortcut: fast D0 pre-commit verification.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: `.`).

  **Default:** `.`
- **`--changed`** — Scan only uncommitted/untracked files.
- **`--strict`** — Fail on warnings as well as errors.
- **`--lang <LANG>`** — Language filter.

  **Choices:** `rust`, `go`, `typescript`, `wire`, `ts`
- **`--format <FORMAT>`** — Rendered report encoding (`human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`).

  **Choices:** `human`, `json`, `jsonl`, `md`, `tsv`, `compact`, `sarif`, `github`, `markdown`
- **`--json`** — Shorthand for `--format json`.
- **`-q --quiet`** — Short/quiet 1-line output.
- **`-v --verbose`** — Verbose diagnostic output.
- **`-h --help`** — Print help

### Examples

Fast D0 static check before committing

```
unsloppy pre-commit --changed --strict
```

## `unsloppy post-build`

- **Usage:** `unsloppy post-build [FLAGS]`
- **Effect:** read-only

Lifecycle shortcut: D0 + D1 post-build verification gate.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: `.`).

  **Default:** `.`
- **`--strict`** — Treat warnings or degraded optional steps as failure.
- **`--fail-on-taint`** — Fail if the resulting receipt is TAINTED.
- **`--fail-fast`** — Stop at the first failing verification step.
- **`--lang <LANG>`** — Language filter.

  **Choices:** `rust`, `go`, `typescript`, `wire`, `ts`
- **`--skip <SKIP>`** — Comma-separated step names to skip (marks receipt TAINTED).
- **`--with <WITH>`** — Comma-separated deep Rust tools to include (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
- **`--receipt <RECEIPT>`** — Receipt output path (defaults to `.unsloppy/receipt.json` on `pre-pr`).
- **`--json`** — Emit structured JSON receipt.
- **`-h --help`** — Print help

## `unsloppy pre-pr`

- **Usage:** `unsloppy pre-pr [FLAGS]`
- **Effect:** read-only

Lifecycle shortcut: full pre-PR gate with receipt generation.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: `.`).

  **Default:** `.`
- **`--strict`** — Treat warnings or degraded optional steps as failure.
- **`--fail-on-taint`** — Fail if the resulting receipt is TAINTED.
- **`--fail-fast`** — Stop at the first failing verification step.
- **`--lang <LANG>`** — Language filter.

  **Choices:** `rust`, `go`, `typescript`, `wire`, `ts`
- **`--skip <SKIP>`** — Comma-separated step names to skip (marks receipt TAINTED).
- **`--with <WITH>`** — Comma-separated deep Rust tools to include (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
- **`--receipt <RECEIPT>`** — Receipt output path (defaults to `.unsloppy/receipt.json` on `pre-pr`).
- **`--json`** — Emit structured JSON receipt.
- **`-h --help`** — Print help

## `unsloppy gate`

- **Usage:** `unsloppy gate [FLAGS]`
- **Effect:** read-only

Run staged verification (`D0` + `D1` + `D2`) and record an honest receipt.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--phase <PHASE>`** — Verification phase.

  **Choices:** `pre-commit`, `post-build`, `pre-pr`

  **Default:** `post-build`
- **`--strict`** — Fail (exit 2) on warnings or degraded steps when optional tools are missing.
- **`--require-untainted`** — Fail (exit 2) if the resulting receipt is TAINTED.
- **`--fail-fast`** — Stop running later build steps after the first failing step.
- **`--lang <LANG>`** — Filter language pack.

  **Choices:** `rust`, `go`, `typescript`, `wire`, `ts`
- **`--skip <SKIP>`** — Comma-separated step names to skip (always marks receipt TAINTED).
- **`--only <ONLY>`** — Comma-separated step names to run exclusively (always marks receipt TAINTED).
- **`--timeout <TIMEOUT>`** — Per-step timeout in seconds (overrides default 600s and `UNSLOPPY_GATE_TIMEOUT_SECS`).

  **Environment Variable:** `UNSLOPPY_GATE_TIMEOUT_SECS`

  **Deprecated Environment Variables:** `DESLOP_GATE_TIMEOUT_SECS`
- **`--with <WITH>`** — Comma-separated deep Rust tools to include (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).
- **`--receipt [RECEIPT]`** — Write receipt JSON atomically (defaults to `.unsloppy/receipt.json` when bare `--receipt` is given).
- **`--json`** — Emit structured JSON output.
- **`-h --help`** — Print help

### Exit Status

| Code | Meaning |
| ---- | ------- |
| `0` | all gate steps passed cleanly |
| `1` | invalid flags or receipt I/O error |
| `2` | gate failed, degraded under --strict, or tainted under --require-untainted |

### Examples

Run build gate and write .unsloppy/receipt.json

```
unsloppy gate --phase post-build --strict --receipt
```

Run full pre-PR gate with deep Rust security, unsafe, coverage, UB, and mutation checks

```
unsloppy gate --phase pre-pr --with audit,geiger,llvm-cov,careful,mutants
```

## `unsloppy selftest`

- **Usage:** `unsloppy selftest [--keep] [--json]`

Plant broken and clean fixtures to prove rules and receipt diffs catch real defects.

### Flags
- **`--keep`** — Preserve the temporary scratch directory on disk for manual inspection.
- **`--json`** — Emit structured JSON report.
- **`-h --help`** — Print help

## `unsloppy status`

- **Usage:** `unsloppy status [FLAGS]`
- **Effect:** read-only

Unified repo health snapshot (doctor, static score, receipt, waivers, AI sync).

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: `.`).

  **Default:** `.`
- **`--json`** — Emit structured JSON status snapshot.
- **`--md`** — Emit GitHub-flavored Markdown status summary.
- **`-q --quiet`** — Short/quiet 1-line output.
- **`-v --verbose`** — Verbose diagnostic output.
- **`-h --help`** — Print help

### Examples

Unified doctor + check + receipt + waivers + sync snapshot

```
unsloppy status --json
```

## `unsloppy plan`

- **Usage:** `unsloppy plan [FLAGS]`
- **Effect:** read-only

Prioritized concurrency wave and batch-edit schedule for parallel agents.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: `.`).

  **Default:** `.`
- **`--changed`** — Plan only for changed/untracked files.
- **`--lang <LANG>`** — Language filter.

  **Choices:** `rust`, `go`, `typescript`, `wire`, `ts`
- **`--group-by <GROUP_BY>`** — Grouping dimension for organized buckets.

  **Choices:** `type`, `file`, `directory`, `workspace`, `tool`, `severity`, `language`, `complexity`, `stage`, `certainty`, `false-positive`, `priority`, `rule`
- **`--json`** — Emit structured JSON plan (`concurrency_plan`, `batch_hints`, `facets`, `organized`).
- **`--md`** — Emit Markdown plan.
- **`-q --quiet`** — Short/quiet 1-line output.
- **`-v --verbose`** — Verbose diagnostic output.
- **`--script <SCRIPT>`** — Emit a runnable batch-fix script (`python`, `node`, `shell`) or swarm `prompt`.

  **Choices:** `python`, `node`, `shell`, `prompt`, `py`, `bun`, `sh`, `swarm`
- **`--script-scope <SCRIPT_SCOPE>`** — Limit generated script to `all`, `mechanical-only`, or `blockers-only`.

  **Choices:** `all`, `mechanical-only`, `blockers-only`, `mechanical`, `blockers`
- **`--rule <RULE>`** — Restrict generated script to specific rule IDs (comma-separated or repeatable).
- **`--include-fp`** — Include findings flagged as likely false positives in generated scripts.
- **`-o --out <OUT>`** — Write plan or generated batch script atomically to a file.
- **`-h --help`** — Print help

### Examples

Emit prioritized concurrency waves and batch-edit schedule

```
unsloppy plan --json
```

Generate a wave-ordered dry-run/apply Python batch-fix script

```
unsloppy plan --script python -o unsloppy_batch_fix.py
```

## `unsloppy rules`

- **Usage:** `unsloppy rules [FLAGS] [SUBCOMMAND]`
- **Effect:** read-only

Search, list, or inspect deterministic rules (`list`, `show <RULE_ID>`).

### Flags
- **`--lang <LANG>`** — Language filter when listing rules directly (`unsloppy rules --lang rust`).

  **Choices:** `rust`, `go`, `typescript`, `wire`, `agnostic`, `ts`
- **`--query <QUERY>`** — Case-insensitive keyword filter.
- **`--json`** — Emit JSON catalog.
- **`--md`** — Emit Markdown table.
- **`-h --help`** — Print help

## `unsloppy rules list`

- **Usage:** `unsloppy rules list [FLAGS]`

List deterministic rules (filterable by `--lang` and `--query`).

### Flags
- **`--lang <LANG>`** — Language filter.

  **Choices:** `rust`, `go`, `typescript`, `wire`, `agnostic`, `ts`
- **`--query <QUERY>`** — Case-insensitive keyword filter.
- **`--json`** — Emit JSON catalog.
- **`--md`** — Emit Markdown table.
- **`-h --help`** — Print help

## `unsloppy rules show`

- **Usage:** `unsloppy rules show [--json] <RULE_ID>`

Show complete details, rationale, and fix for one rule ID.

### Arguments
- **`<RULE_ID>`** — Exact rule ID (case-insensitive).

### Flags
- **`--json`** — Emit JSON rule record.
- **`-h --help`** — Print help

## `unsloppy waivers`

- **Usage:** `unsloppy waivers [--cwd <CWD>] [--json] [SUBCOMMAND]`
- **Effect:** read-only

List or validate project waivers (`list`, `check`).

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: `.`).

  **Default:** `.`
- **`--json`** — Emit structured JSON.
- **`-h --help`** — Print help

## `unsloppy waivers list`

- **Usage:** `unsloppy waivers list [--cwd <CWD>] [--json]`

List active, expired, and stale waivers from `.unsloppy/waivers.json`.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: `.`).

  **Default:** `.`
- **`--json`** — Emit structured JSON.
- **`-h --help`** — Print help

## `unsloppy waivers check`

- **Usage:** `unsloppy waivers check [--cwd <CWD>] [--json]`

Verify zero expired or stale waivers (exits 2 if any exist).

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: `.`).

  **Default:** `.`
- **`--json`** — Emit structured JSON.
- **`-h --help`** — Print help

## `unsloppy inspect`

- **Usage:** `unsloppy inspect [FLAGS] [PATHS]…`

Read a receipt or diff base vs. head receipts to block silent regressions.

### Arguments
- **`[PATHS]…`** — Receipt path (or `<base> <head>` when `--diff` is set).

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--diff`** — Compare `<base-receipt.json>` vs. `<head-receipt.json>` and fail on regressions.
- **`--json`** — Emit structured JSON output.
- **`-h --help`** — Print help

### Examples

Block silent regressions between two verification receipts

```
unsloppy inspect --diff base.json .unsloppy/receipt.json
```

## `unsloppy waive`

- **Usage:** `unsloppy waive <FLAGS> <RULE>`
- **Effect:** modifies state

Record an explicit, justified rule waiver in `.unsloppy/waivers.json`.

### Arguments
- **`<RULE>`** — Rule ID to waive (for example `RUST_CLONE_DENSITY`).

### Flags
- **`--reason <REASON>`** — Technical justification explaining why this exception is safe (>= 12 chars).
- **`--file <FILE>`** — Limit waiver to a single workspace-relative POSIX file path.
- **`--expires <EXPIRES>`** — Expiration date (`YYYY-MM-DD`) after which `CORE_EXPIRED_WAIVER` fails.
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--json`** — Emit JSON record.
- **`-h --help`** — Print help

### Examples

Record a justified exception in .unsloppy/waivers.json

```
unsloppy waive RUST_CLONE_DENSITY --reason "Verified non-empty invariant above"
```

## `unsloppy deps`

- **Usage:** `unsloppy deps [--cwd <CWD>] [--json]`

Inspect `Cargo.lock` duplicate versions, git sources, native TLS, and workspace features.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--json`** — Emit machine-readable JSON output.
- **`-h --help`** — Print help

## `unsloppy dsm`

- **Usage:** `unsloppy dsm [--cwd <CWD>] [--json]`

Render workspace Dependency Structure Matrix (DSM) and verify crate layering.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--json`** — Emit machine-readable JSON output.
- **`-h --help`** — Print help

## `unsloppy timings`

- **Usage:** `unsloppy timings [FLAGS]`

Parse `cargo build --timings` HTML and highlight slow duplicate crates.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--file <FILE>`** — Explicit path to `cargo-timing*.html`.
- **`--json`** — Emit JSON report.
- **`-h --help`** — Print help

## `unsloppy ai`

- **Usage:** `unsloppy ai <SUBCOMMAND>`

Sync multi-agent harnesses, inspect offline crate APIs, build copy-review packets, or install hooks.

### Flags
- **`-h --help`** — Print help

## `unsloppy ai sync`

- **Usage:** `unsloppy ai sync [FLAGS]`

Generate or drift-check Antigravity, Claude Code, Codex, and Cursor plugin files.

### Flags
- **`--out <OUT>`** — Output repository directory (default: current directory `.`).
- **`--cwd <CWD>`** — Alias for `--out`.
- **`--check`** — Verify generated files match canonical `ai/` sources without modifying disk.
- **`--json`** — Emit JSON report.
- **`-h --help`** — Print help

## `unsloppy ai review-copy`

- **Usage:** `unsloppy ai review-copy [--json]`

Build a blinded copy-clarity review packet across help, rules, principles, and skills.

### Flags
- **`--json`** — Emit JSON report.
- **`-h --help`** — Print help

## `unsloppy ai crate-context`

- **Usage:** `unsloppy ai crate-context [FLAGS]`

Generate offline crate-context guidance or inspect a cached crate's `pub` API.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--crate <CRATE>`** — Inspect a workspace or cached `$CARGO_HOME` dependency's `pub` API offline.
- **`--write`** — Write generated project context to `.unsloppy/crate-context.md`.
- **`--json`** — Emit JSON report.
- **`-h --help`** — Print help

## `unsloppy ai hooks`

- **Usage:** `unsloppy ai hooks [FLAGS]`
- **Effect:** modifies state

Install or preview verification hooks for Claude Code, Codex, Cursor, Antigravity, or Git.

### Flags
- **`--cwd <CWD>`** — Target repository directory (default: current directory `.`).

  **Default:** `.`
- **`--provider <PROVIDER>`** — Target client provider.

  **Choices:** `claude`, `codex`, `cursor`, `antigravity`, `git`, `all`, `agy`

  **Default:** `all`
- **`--dry-run`** — Preview hook changes without writing to disk.
- **`--json`** — Emit JSON report.
- **`-h --help`** — Print help

## `unsloppy mcp`

- **Usage:** `unsloppy mcp [SUBCOMMAND]`

Run the `rmcp 3.14` stdio MCP server or print/check/install client registrations.

### Flags
- **`-h --help`** — Print help

## `unsloppy mcp serve`

- **Usage:** `unsloppy mcp serve`

Run the `rmcp 3.14` stdio MCP server.

### Flags
- **`-h --help`** — Print help

## `unsloppy mcp print`

- **Usage:** `unsloppy mcp print [--client <CLIENT>] [--with-tokensave]`

Print ready-to-paste MCP client configuration snippets.

### Flags
- **`--client <CLIENT>`** — Target client config format.

  **Choices:** `claude`, `codex`, `cursor`, `antigravity`, `all`, `agy`

  **Default:** `all`
- **`--with-tokensave`** — Also include the companion `tokensave` MCP server block in printed configs.
- **`-h --help`** — Print help

## `unsloppy mcp status`

- **Usage:** `unsloppy mcp status [--json]`

Check MCP registration and `tokensave` status across clients.

### Flags
- **`--json`** — Emit structured JSON output.
- **`-h --help`** — Print help

## `unsloppy mcp install`

- **Usage:** `unsloppy mcp install <FLAGS>`

Register `unsloppy` MCP server with Claude Code, Codex, Cursor, or Antigravity.

### Flags
- **`--provider <PROVIDER>`** — Target provider to register or remove.

  **Choices:** `claude`, `codex`, `cursor`, `antigravity`, `all`, `agy`
- **`--scope <SCOPE>`** — Registration scope.

  **Choices:** `user`, `project`, `local`

  **Default:** `user`
- **`--dry-run`** — Preview exact commands or config edits without modifying disk.
- **`--json`** — Emit structured JSON output.
- **`-h --help`** — Print help

## `unsloppy mcp uninstall`

- **Usage:** `unsloppy mcp uninstall <FLAGS>`

Remove `unsloppy` MCP server registration from Claude Code, Codex, Cursor, or Antigravity.

### Flags
- **`--provider <PROVIDER>`** — Target provider to register or remove.

  **Choices:** `claude`, `codex`, `cursor`, `antigravity`, `all`, `agy`
- **`--scope <SCOPE>`** — Registration scope.

  **Choices:** `user`, `project`, `local`

  **Default:** `user`
- **`--dry-run`** — Preview exact commands or config edits without modifying disk.
- **`--json`** — Emit structured JSON output.
- **`-h --help`** — Print help

## `unsloppy completions`

- **Usage:** `unsloppy completions <SHELL>`

Generate shell completion scripts via `usage-rs`.

### Arguments
- **`<SHELL>`** — Target shell for completion script generation.

  **Choices:** `bash`, `zsh`, `fish`, `powershell`, `elvish`, `pwsh`

### Flags
- **`-h --help`** — Print help

## `unsloppy spec`

- **Usage:** `unsloppy spec`
- **Aliases:** `usage`

Emit the portable Usage KDL specification for `unsloppy` (alias: `usage`).

### Flags
- **`-h --help`** — Print help

## Configuration

Read from, in ascending precedence — the last one that names a setting wins:

- `unsloppy.toml` — and in every parent directory
- `deslop.toml` — and in every parent directory


### `crate_order`

- **Type:** `option<list<string>>`
- **Optional:** true

Enforced topological crate ordering for `unsloppy dsm`.

### `disabled_rules`

- **Type:** `option<list<string>>`
- **Optional:** true

Rule IDs disabled across the repository.

### `exclude_dirs`

- **Type:** `option<list<string>>`
- **Optional:** true

Directory prefixes excluded from scanning.

### `gate_timeout_secs`

- **Type:** `uint`
- **Default:** `600`
- **Set with:** `UNSLOPPY_GATE_TIMEOUT_SECS`

Per-step gate timeout in seconds.

### `languages`

- **Type:** `option<list<string>>`
- **Optional:** true

Enabled language packs (`rust`, `go`, `typescript`, `wire`).

### `layer_order`

- **Type:** `option<list<string>>`
- **Optional:** true

Enforced architectural layer ordering.

### `max_prod_file_lines`

- **Type:** `option<uint>`
- **Optional:** true

Default line cap for production source files.

### `rust_all_features`

- **Type:** `option<bool>`
- **Optional:** true

Enable `--all-features` during Rust gate checks.

### `rust_deep_checks`

- **Type:** `option<list<string>>`
- **Optional:** true

Deep Rust checks enabled automatically (`audit`, `geiger`, `llvm-cov`, `careful`, `mutants`, `all`).

### `rust_features`

- **Type:** `option<list<string>>`
- **Optional:** true

Cargo feature names enabled during Rust gate checks.

### `rust_min_coverage_lines`

- **Type:** `option<uint>`
- **Optional:** true

Minimum required line-coverage percentage when `llvm-cov` runs.

### `rust_no_default_features`

- **Type:** `option<bool>`
- **Optional:** true

Pass `--no-default-features` during Rust gate checks.

### `rust_target`

- **Type:** `option<string>`
- **Optional:** true

Target triple passed to Cargo during Rust gate checks.

### `ts_layer_order`

- **Type:** `option<list<string>>`
- **Optional:** true

Enforced TypeScript module layer ordering.

### `ts_tla_specs`

- **Type:** `option<list<string>>`
- **Optional:** true

Workspace-relative paths to TLA+ specs for TypeScript formal checks.

### `wire_client_dirs`

- **Type:** `option<list<string>>`
- **Optional:** true

Cross-language client directories checked by the wire contract pack.

### `wire_dto_types`

- **Type:** `option<list<string>>`
- **Optional:** true

Cross-language DTO type names checked by the wire contract pack.