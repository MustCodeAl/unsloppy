# Google Antigravity Integration Guide

`unsloppy` ships a native, Marketplace-ready **Google Antigravity** plugin and project-local `.agents/` workspace harness generated deterministically from `ai/` via `unsloppy ai sync`. It combines lifecycle hooks, always-on and glob-scoped rules, 10 synced skills, 2 independent reviewer/verifier agents, an interactive MCP App workbench (`ui/deslop-dashboard.html`), and a 14-tool `rmcp` `3.14` stdio MCP server.

---

## 1. Quick Install & Local Validation (`agy plugin`)

Validate the plugin locally with Antigravity's official validator and install it directly from your clone:

```bash
# Validate manifest, MCP server, hooks, rules, agents, and skills
agy plugin validate .

# Install the local plugin into your Antigravity profile
agy plugin install .

# Inspect discovered plugin components and agents
agy plugin list
agy agents

# Start a dedicated read-only verification session
agy --agent deslop-verifier
```

---

## 2. Complete Antigravity Plugin & Workspace Anatomy (`unsloppy ai sync`)

Running `unsloppy ai sync` regenerates every plugin and workspace file from canonical `ai/` sources (`sync_harnesses` in `crates/ai-harness/src/sync.rs`), marks `scripts/antigravity-hook.sh` executable (`0o755`), and removes stale `openai.yaml` files when `disable-model-invocation` is false:

| Generated Path | Role in Antigravity |
|---|---|
| `.antigravity-plugin/plugin.json` & `plugin.json` | Native Antigravity manifest (`$schema: https://antigravity.google/schemas/v1/plugin.json`), `displayName: "unsloppy"`, `logo: "assets/logo.svg"`, and 3 clickable `suggestedPrompts`. |
| `assets/logo.svg` | 128×128 high-contrast square SVG badge legible on both Light and Dark themes. |
| `ui/deslop-dashboard.html` | Self-contained interactive HTML workbench UI (dark/light adaptive, Antigravity `postMessage` bridge, drag-and-drop JSON/receipt viewer, and Python batch-fix script generator). |
| `mcp_config.json` (and `.mcp.json`) | Plugin-bundled MCP server definition (`unsloppy mcp`, 14 tools, 6 guided prompts). |
| `hooks.json` + `scripts/antigravity-hook.sh` | Plugin lifecycle hooks (`deslop-guard` group: `SessionStart`, `PostToolUse`, `Stop`). |
| `rules/AGENTS.md` | Always-on plugin rule enforcing `tokensave`-first exploration, post-edit `unsloppy check --changed --strict`, honest receipts, human-only waivers, read-only swarm workers, `mbx` builds, and `anti-slop` Delivery Gate pairing. |
| `rules/rust-guardrails.md` | Glob-scoped rule (`trigger: glob`, `globs: "**/*.rs, **/Cargo.toml"`) enforcing `.unsloppy/crate-context.md`, zero `unwrap`/`expect`/`panic`/`process::exit`, `<= 500`-line cohesive files, `unsloppy dsm`, and `mbx`. |
| `rules/go-ts-guardrails.md` | Glob-scoped rule (`trigger: glob`, `globs: "**/*.go, **/*.ts, **/*.tsx, **/*.js, **/*.jsx"`) enforcing Go/TS/wire checks (`--lang go|ts|wire`). |
| `.agents/rules/deslop-guardrails.md` | Workspace-local guardrail rule discovered automatically when opening a repo directly. |
| `.agents/skills.json` & `.agents/agents.json` | Project-local Antigravity discovery manifests (`{ "entries": [{ "path": "../skills" | "../agents" }] }`). |
| `skills/<slug>/SKILL.md` (10 skills) | Canonical verification & Rust engineering skills (with `agents/openai.yaml` `allow_implicit_invocation: false` emitted for explicit-invocation skills). |
| `agents/<slug>.md` (2 agents) | Bundled independent agents: `deslop-verifier.md` and `copy-clarity-reviewer.md`. |

Verify zero drift in CI at any time (`unsloppy ai sync --check` exits non-zero if any generated file differs from `ai/`):

```bash
unsloppy ai sync --check
```

---

## 3. Synced Skills (10) & Bundled Agents (2)

### 3.1 All 10 Synced Skills (`crates/ai-harness/src/catalog.rs`)

| Skill Slug | Explicit-Only (`openai.yaml`) | Purpose |
|---|---|---|
| `setup-deslop` | No | Onboard a repo with `unsloppy doctor`, `unsloppy init --apply`, hooks, and MCP wiring. |
| `deslop-router` | Yes | Route tasks to `unsloppy_check`, `unsloppy_dsm`, `unsloppy_deps`, `unsloppy_crate_context`, and companion tools (bundles `references/principles.md` & `references/eval-rubric.md`). |
| `formal-verification` | Yes | Wire `cargo-kani`, `cargo-anneal`, `cargo-careful`, and `tla-ts` specs (`D2`). |
| `deletion-first-audit` | Yes | Identify dead code, redundant abstractions, and over-engineered knobs to delete before refactoring. |
| `comment-and-prose-hygiene` | Yes | Enforce concise, accurate comments and non-slop prose. |
| `blast-radius` | Yes | Map transitive callers, crate layering, and wire impact before broad refactors. |
| `copy-clarity-review` | Yes | Audit CLI help, diagnostics, and docs for first-read What/Why/Fix clarity (`unsloppy ai review-copy`). |
| `rust-metacognition` | No | Reason across Domain, Design, and Mechanics layers before editing Rust or adding `.clone()`. |
| `rust-review` | Yes | Prioritize Rust code reviews (Soundness, Errors, API, Idioms, Docs/Tests) with rule citations. |
| `rust-port` | Yes | Migrate C/C++/Python/Go/JS/TS modules to idiomatic Rust with behavioral-parity tests and `PORTING.md`. |

### 3.2 Both Bundled Agents (`agents/*.md`)

- **`deslop-verifier`** (`mainAgent: true`, `subagent: true`, `commandExecutionPolicy: sandbox`, `inheritMcp: true`, skills: `deslop-router`, `rust-review`): Read-only verification specialist that runs `unsloppy_doctor`, `unsloppy_check` (`changed: true, strict: true`), `unsloppy_dsm`, `unsloppy_deps`, `unsloppy_gate` (`phase: "post-build", strict: true`), and `unsloppy_inspect`, reporting exact `file:line`, `rule_id`, and fixes without agent-authored waivers.
- **`copy-clarity-reviewer`**: Independent blind reviewer that audits `unsloppy_review_copy` packets (CLI help, rules, principles, skills) and returns `PASS` or `NEEDS_CLARIFICATION` with concrete rewrites.

---

## 4. Interactive Workbench UI (`ui/deslop-dashboard.html`)

`ui/deslop-dashboard.html` is a self-contained, zero-dependency HTML/CSS/JS workbench embedded in the plugin (`ANTIGRAVITY_DASHBOARD_HTML`).

- **7 Views (Keyboard Shortcuts `1`–`7`)**:
  1. `triage` (`1`): Findings & Triage with severity/priority/rule/tool/certainty/false-positive filters (`/` focuses search).
  2. `batch` (`2`): Batch-Fix Studio generating copyable/downloadable Python remediation scripts grouped by wave.
  3. `diff` (`3`): Base vs. Head Receipt Diff viewer.
  4. `waivers` (`4`): Waiver Manager drafting valid human `unsloppy waive` CLI commands with 12+ char reasons and expiration dates.
  5. `config` (`5`): Visual editor for `unsloppy.toml`, hooks, and custom Antigravity rule snippets.
  6. `commands` (`6`): Command Runner & 14-tool MCP Catalog builder.
  7. `doctor` (`7`): Toolchain Diagnostics viewer (`DEMO_DOCTOR` or pasted `unsloppy doctor --json`).
- **Dark/Light Adaptive Theme**: Persists `deslop-theme` (`dark` / `light`) in `localStorage`.
- **Drag-and-Drop / Paste JSON**: Drop or paste output from `unsloppy check --json`, `unsloppy gate --json`, `unsloppy inspect --json`, or `unsloppy doctor --json`.
- **Antigravity Host `postMessage` Bridge**:
  - **Inbound (Host -> UI)**: Listens on `window.addEventListener("message", ev => ...)` for payloads containing `findings`, `summary`, `audit`, or `structured`, normalizing them into live state (`Live Antigravity MCP`).
  - **Outbound (UI -> Host)**: Calls `window.parent.postMessage({ source: "deslop-workbench", type, payload }, "*")` via `dispatchHost(...)` with automatic clipboard fallback when opened standalone in a browser.

---

## 5. Lifecycle Hooks & CamelCase JSON Protocol

Antigravity supports `unsloppy` hooks in two places:
1. **Plugin-bundled `hooks.json`** (named group `"deslop-guard"`): Invokes `./scripts/antigravity-hook.sh session-start|post-edit|stop`.
2. **Workspace-installed `.agents/hooks.json`** (named group `"unsloppy-guard"`): Generated in any target repository by `unsloppy ai hooks --provider antigravity`:

```bash
unsloppy ai hooks --provider antigravity --dry-run
unsloppy ai hooks --provider antigravity
```

### Exact Hook Configuration & Stdin/Stdout JSON Protocol

`scripts/antigravity-hook.sh` reads stdin JSON, extracts `"cwd"` to `cd` into the active workspace, exits cleanly with `{}` if `unsloppy` is not on `PATH`, and emits Antigravity's camelCase JSON responses:

| Hook Event | Matcher / Timeout | Action Executed | Stdout JSON Response |
|---|---|---|---|
| `SessionStart` | `timeout: 5` | Checks for `.unsloppy/crate-context.md` (or `.deslop/crate-context.md`). | When present: `{"injectSteps":[{"userMessage":"unsloppy workspace context is ready at .unsloppy/crate-context.md. Prefer unsloppy_check/unsloppy_dsm MCP tools and keep parallel subagents read-only for receipts."}]}`<br>Otherwise: `{}` |
| `PostToolUse` | `matcher: "edit_file\|write_file\|replace_file_content\|multi_replace_file_content"`, `timeout: 15` | Runs `unsloppy check --changed >/dev/null 2>&1 \|\| true` | `{}` |
| `Stop` | `timeout: 30` | Runs `unsloppy check --changed --strict >/dev/null 2>&1` | On pass (`exit 0`): `{}`<br>On findings: `{"decision":"continue","reason":"unsloppy check --changed --strict reported findings. Run unsloppy check --changed --strict (or unsloppy_check) and fix errors before finishing."}` |

Note: Returning `{"decision":"continue","reason":"..."}` on `Stop` prevents the agent from concluding a task with blocking errors or strict warnings, instructing it to inspect and fix findings first.

---

## 6. MCP Server Setup & Allowlists (`mcp-dock-lib-rs` `v0.4.0`)

Google Antigravity reads standalone MCP definitions from two scopes (in addition to plugin-bundled `mcp_config.json`):

- **Global (user scope)**: `~/.gemini/config/mcp_config.json`
- **Workspace (project scope)**: `<workspace>/.agents/mcp_config.json`

### Automatic Installation & Drift Inspection

```bash
# Preview workspace-scoped Antigravity MCP registration
unsloppy mcp install --provider antigravity --scope project --dry-run

# Apply workspace-scoped (.agents/mcp_config.json) or user-scoped (~/.gemini/config/mcp_config.json)
unsloppy mcp install --provider antigravity --scope project
unsloppy mcp install --provider antigravity --scope user

# Check registration status (registered / drifted / not-registered) + tokensave status
unsloppy mcp status

# Remove registration later
unsloppy mcp uninstall --provider antigravity --scope project
```

### Printing Config Snippets (with Optional `tokensave`)

```bash
unsloppy mcp print --client antigravity
unsloppy mcp print --client antigravity --with-tokensave
```

Example `.agents/mcp_config.json` with both servers:

```json
{
  "mcpServers": {
    "unsloppy": {
      "command": "unsloppy",
      "args": ["mcp"]
    },
    "tokensave": {
      "command": "tokensave",
      "args": ["serve"]
    }
  }
}
```

### Recommended Antigravity Permission Allowlist

All 14 MCP tools (`unsloppy_doctor`, `unsloppy_check`, `unsloppy_gate`, `unsloppy_inspect`, `unsloppy_deps`, `unsloppy_ai_sync`, `unsloppy_review_copy`, `unsloppy_selftest`, `unsloppy_crate_context`, `unsloppy_dsm`, `unsloppy_timings`, `unsloppy_rules`, `unsloppy_init`, `unsloppy_hooks_install`) enforce human-only waivers (`unsloppy waive` CLI only). In Antigravity permission settings:

- Allow all `unsloppy` tools: `mcp(unsloppy/*)`
- Allow read-only checks only: `mcp(unsloppy/unsloppy_check)`, `mcp(unsloppy/unsloppy_dsm)`, `mcp(unsloppy/unsloppy_doctor)`, `mcp(unsloppy/unsloppy_crate_context)`
- When paired with `tokensave`: `mcp(tokensave/*)`

See [`docs/MCP_SERVER.md`](MCP_SERVER.md) for all 14 tool schemas and 6 guided prompts (`rust_best_practices`, `rust_metacognition`, `rust_review`, `rust_port`, `deletion_first_audit`, `copy_clarity_review`).

---

## 7. Multi-Agent Orchestration: Subagents, `/swarm` & `/run-workflow`

1. **Generate offline context once before spawning workers**:
   ```bash
   unsloppy ai crate-context --write
   ```
   The `SessionStart` hook surfaces `.unsloppy/crate-context.md` automatically so every worker reads exact workspace edition, MSRV, workspace lints, `crate_order`, internal edges, and enabled features.
2. **Keep parallel workers read-only for receipts**:
   - Have `/swarm` workers and subagents call `unsloppy_check` (`changed: true, strict: true`), `unsloppy_dsm`, `unsloppy_deps`, and `unsloppy_crate_context` (or delegate verification to `deslop-verifier`).
   - Do **not** let multiple workers call `unsloppy_gate` with `receipt: true` concurrently in the same root.
3. **Run the final gate once in the orchestrator**:
   After parallel worker branches merge, run:
   ```bash
   unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json
   ```
   and verify with `unsloppy inspect`.
4. **Prevent Cargo target lock contention across git worktrees**:
   Use `mr-boxington` (`mbx setup`) and unset any shared `CARGO_TARGET_DIR` across worktrees.
5. **Pair `tokensave` + `unsloppy` + `anti-slop`**:
   ```bash
   agy plugin install https://github.com/miqdadbadjuber/anti-slop
   ```
   - **`tokensave`**: Semantic graph navigation (`tokensave_context`, `tokensave_search`, `tokensave_callers`, `tokensave_impact`, `tokensave_read`).
   - **`unsloppy`**: Deterministic `D0`/`D1`/`D2` checks, DSM layering, and tamper-evident receipts.
   - **`anti-slop`** (+ `DESIGN.md`): `A1` UI/copy/WCAG-contrast/comment Delivery Gate.

---

## 8. Troubleshooting Antigravity Integration

- **`Stop` hook keeps returning `decision: "continue"`**: Run `unsloppy check --changed --strict` in your terminal to see the exact `file:line`, `rule_id`, and `fix:` (some warnings block under `--strict`). Fix the findings or, if a genuine invariant justifies an exception, have a human record it with `unsloppy waive <RULE_ID> --reason "..."`.
- **`SessionStart` hook returns `{}` instead of `injectSteps`**: `.unsloppy/crate-context.md` does not exist yet—run `unsloppy ai crate-context --write` in the workspace root.
- **`agy plugin validate .` fails after editing `ai/` files**: Regenerate plugin manifests, rules, skills, and agents with `unsloppy ai sync` and verify with `unsloppy ai sync --check`.
- **Antigravity MCP tools are stale or missing after upgrading `unsloppy`**: Run `unsloppy mcp status` to detect binary-path drift, then run `unsloppy mcp install --provider antigravity --scope project` (or `--scope user`).
- **Workspace `.agents/hooks.json` vs. plugin `hooks.json`**: The bundled plugin uses `"deslop-guard"` + `./scripts/antigravity-hook.sh`, whereas `unsloppy ai hooks --provider antigravity` installs `"unsloppy-guard"` using inline `sh -c` commands in `.agents/hooks.json` so any repo works without copying `scripts/antigravity-hook.sh`. Both emit the exact same camelCase JSON responses.
