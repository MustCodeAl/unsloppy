# Output Formats, Filtering & Triage Reference

`unsloppy check` (and `unsloppy pre-commit`) supports **8 output formats** (with extension and name aliases), **3 verbosity modes**, **13 grouping dimensions**, **11 multi-facet filters**, **JSON field/section projection**, and an actionable **Batch-Fix Plan** with concurrency waves.

---

## 1. Output Formats & `--out` Auto-Inference

Select an output encoding either with `--format <FORMAT>` or with one of the mutually exclusive shorthand flags (`--format` and shorthand flags cannot be combined):

| `--format` Value | Accepted Aliases | Shorthand Flag | Intended Consumer | Color Behavior |
|---|---|---|---|---|
| `human` | `text` | _(default)_ | Interactive terminal operators | TTY-aware 16-color ANSI via `anstream` |
| `json` | — | `--json` | Automation, MCP parity, batch scripts | Always unstyled (`ColorChoice::Never`) |
| `jsonl` | `ndjson` | `--jsonl` | Streaming pipelines (`jq`, log ingestion) | Always unstyled (`ColorChoice::Never`) |
| `md` | `markdown` | `--md` | PR comments, docs, issue summaries | Plain Markdown tables |
| `tsv` | — | `--tsv` | Ultra-low-token LLM context / spreadsheets | Plain tab-separated text |
| `compact` | `short`, `pipe` | `--compact` | Ultra-dense 1-line-per-rule summaries | Plain pipe-delimited text |
| `sarif` | — | `--sarif` | GitHub Code Scanning / SARIF 2.1.0 viewers | Always unstyled (`ColorChoice::Never`) |
| `github` | `gha` | `--github` | GitHub Actions PR diff annotations | Workflow commands (`::error` / `::warning`) |

### Atomic File Output (`--out` / `-o`)

Pass `-o <FILE>` or `--out <FILE>` to write rendered output atomically via temp-file + rename (`core_io::atomic_write`) instead of printing to stdout. When neither `--format` nor a shorthand flag is passed, `unsloppy` infers the format from the file extension via `parse_output_format`:

```bash
unsloppy check --out report.sarif    # Automatically renders SARIF 2.1.0
unsloppy check -o findings.jsonl     # Automatically renders JSONL
unsloppy check -o triage.md          # Automatically renders Markdown tables
unsloppy check -o report.tsv         # Automatically renders TSV
```

### Terminal Color Control (`--color`)

`unsloppy` uses standard 16-color ANSI SGR tones (`anstyle` + `anstream`) with zero hardcoded RGB/hex values so output adapts to light and dark terminal themes:

- `--color auto` *(default)*: Colors enabled only on color-capable interactive TTYs; automatically stripped when piped or redirected.
- `--color always`: Always emits 16-color ANSI SGR codes.
- `--color never`: Strips all ANSI escape sequences.
- Environment variable **`UNSLOPPY_COLOR`** sets the global default (`auto`, `always`, `never`).
- Standard terminal conventions are respected automatically: `NO_COLOR=1`, `CLICOLOR=0`, or `TERM=dumb` disables styling; `CLICOLOR_FORCE=1` forces styling when piped.
- `json`, `jsonl`, and `sarif` formats unconditionally force `ColorChoice::Never`.

---

## 2. Format Specifications

### `human` (Default)

- When zero findings match: prints `PASS <files> files [· <N> waived] · <ms> ms · score 100/100`.
- When findings exist:
  - Prints a `Legend:` header (`ERROR=blocking · WARN=review · P0-P3=priority (0=highest)` plus `+=new`, `↑=worsened`, `~=likely false positive` when applicable).
  - Groups findings (default `--group-by rule` in `check`), deduplicating identical `why:` and `fix:` blocks once per rule.
  - Displays up to **8 sample locations** per rule in normal mode, with `… +N more in M files (pass -v / --verbose to show all)` when truncated.
  - Displays inline `▸` code snippets (up to 110 characters) for every `ERROR`-severity finding.
  - Appends the **Batch-Fix Plan** when any rule has `>= 2` actionable hits.
  - Ends with a verdict line containing counts, optional `(N likely-fp)` and `N waived`, file count, duration, numeric score, and a **10-cell visual score meter**:
    ```text
    FAIL  2 errors, 4 warnings · 38 files · 142 ms · score 84/100 [████████░░]
    ```

### `json`

Emits a pretty-printed JSON object containing 7 top-level sections (shapeable with `--sections` and `--fields`):

- `summary`: `{ files_scanned, errors, warnings, waived_count, stale_waivers, score, duration_ms }`
- `facets`: aggregated counts across `by_type`, `by_file`, `by_directory`, `by_workspace`, `by_tool`, `by_severity`, `by_language`, `by_complexity`, `by_stage`, `by_certainty`, and `false_positives` (`{ possible_false_positives, likely_true_positives }`)
- `organized`: `{ group_by, total_groups, groups: [{ key, count, highest_priority, errors, warnings, possible_false_positives, files, rules, items }] }`
- `by_file`: per-file summary array sorted by priority rank, errors descending, total descending, path ascending
- `batch_hints`: per-rule remediation array (`strategy`, `patch_kind`, `parallel_safe`, `targets` with `lines_desc`, `tool_recipes`, `verify_cmd`)
- `concurrency_plan`: deadlock-safe serial barrier + disjoint parallel worker wave schedule (`max_safe_parallelism`, `coordinator_rule`, `hazards`, `waves`)
- `findings`: array of per-finding objects

### `jsonl` (`ndjson`)

Emits 1 compact JSON object per line (governed by `--fields` and `-q`/`-v`), followed by a trailing summary record when not in `--quiet` mode:

```json
{"_summary":true,"files_scanned":38,"errors":1,"warnings":2,"waived_count":0,"score":92,"duration_ms":85}
```

### `md` (`markdown`)

Emits a heading (`## deslop PASS|WARN|FAIL — <counts> · score <N>/100 (<files> files · <ms>ms)`), followed by `### <bucket> (<count>)` sections grouped by `--group-by` with rule-collapsed Markdown tables:
- Normal / Quiet columns: `| Prio | Sev | Rule | Locations | Fix |`
- Verbose (`-v`) columns: `| Prio | Sev | Rule | Count | Locations | Type | Tool | Fix |`

### `tsv`

Single header row + tab-delimited rows (tabs and newlines sanitized to spaces):
- Default / `-v` (14 columns): `prio`, `sev`, `rule_id`, `type`, `tool`, `lang`, `stage`, `complexity`, `cert`, `workspace`, `file`, `line`, `what`, `fix`
- Quiet (`-q`, 5 rule-collapsed columns): `prio`, `sev`, `rule_id`, `locations`, `fix`

### `compact` (`short` / `pipe`)

Ultra-dense pipe-delimited output with rule-collapsed locations, a `#schema:` header, and a `#summary:` footer:

```text
#schema:sev|prio|rule|locations|fix
error|P1|RUST_PROD_UNWRAP|crates/api/src/lib.rs:42,58|Propagate with `?` instead of `.unwrap()`.
#summary:2 errors|score:91/100|files:14|48ms
```

### `sarif`

Outputs **SARIF v2.1.0** (`version: "2.1.0"`, `runs[0].tool.driver.name = "unsloppy"`), mapping `Severity::Error` to `"error"`, `Severity::Warning` to `"warning"`, `message.text` to `"<what> Why: <why> Fix: <fix>"`, and `physicalLocation` (`artifactLocation.uri`, `region.startLine`).

### `github` (`gha`)

Outputs one GitHub Actions workflow annotation per finding:

```text
::error file=crates/api/src/lib.rs,line=42::[RUST_PROD_UNWRAP] ... — Fix: ...
::warning file=crates/api/src/lib.rs,line=90::[RUST_CLONE_DENSITY] ... — Fix: ...
```

---

## 3. Verbosity Modes (`-q`, Default, `-v`)

`-q` / `--quiet` and `-v` / `--verbose` are mutually exclusive flags (`VerbosityGroup`).

| Mode | Flag | Human Output | JSON / Structured Output |
|---|---|---|---|
| **Quiet** | `-q`, `--quiet` | 1 line per rule: `<SEV> <PRIO> <RULE_ID> <file:line,line> — <fix>`, plus single-line totals (`<counts> · score <N>/100 · <ms>ms`). | Top-level keys trimmed to `summary`, `organized`, `findings` (plus scalar counters if present). Per-finding keys trimmed to `rule_id`, `priority`, `severity`, `file`, `line`, `certainty`, `possible_false_positive`, `fix`. `jsonl` omits `_summary`; `tsv` drops to 5 rule-collapsed columns. |
| **Normal** | _(default)_ | Rule-grouped (or bucketed by `--group-by`), shared `why:`/`fix:`, up to 8 sample locations per rule, inline `▸` snippet on `ERROR` findings, Batch-Fix Plan (`start:` shows top 4 files), 10-cell score meter. | All 7 top-level JSON sections and all 22 per-finding keys. `jsonl` includes `_summary`; `tsv` emits 14 columns. |
| **Verbose** | `-v`, `--verbose` | Every finding rendered individually (`render_verbose_finding`): priority + facet tag `[type · tool · stage · complexity · certainty]`, optional `[likely-fp]` badge, `What:`, `Why :`, `Fix :`, `FP? :` (when likely false positive), `Meta:` (`lang`, `layer`, `ws`, `dir`, `priority` reason), `Code:` line-gutter preview (`  42 │ ...`), full line lists in Batch-Fix Plan `start:`, and `Waive:` command hint. | Full JSON payload; `md` expands to the 8-column table with `Count`, `Type`, and `Tool`. |

---

## 4. Grouping Dimensions (`--group-by`)

`unsloppy check --group-by <DIM>` (and `unsloppy plan --group-by <DIM>`) accepts **13 dimensions**. Default is `rule` for `unsloppy check` and `file` for `unsloppy plan`.

| Dimension (`--group-by`) | Accepted Aliases | Bucket Value Source |
|---|---|---|
| `type` | `category`, `kind` | `security`, `verification`, `coverage`, `testing`, `performance`, `build`, `waiver`, `architecture`, `complexity`, `reliability`, `dead-code`, `hygiene` |
| `file` | `path` | Workspace-relative POSIX file path |
| `directory` | `dir`, `folder` | Parent directory prefix (`.` for repo root) |
| `workspace` | `crate`, `package`, `pkg` | Derived workspace member / crate / package root |
| `tool` | `source`, `analyzer` | Originating tool (`unsloppy`, `tokensave`, `deslopfy`, `deslop-please`, `antislop`, `cargo-audit`, `cargo-geiger`, `cargo-llvm-cov`, `cargo-mutants`, `cargo-careful`, `cargo-anneal`, `cargo-hakari`, `cargo-vet`, `rust-anything`, `fast-anything`, `custom-rule`) |
| `severity` | `sev` | `error` or `warning` |
| `language` | `lang` | `rust`, `go`, `typescript`, `cross-wire`, `agnostic` |
| `complexity` | `effort` | `trivial`, `moderate`, `structural` |
| `stage` | `phase`, `layer` | `pre-commit`, `post-build`, `pre-pr`, `review` |
| `certainty` | `confidence` | `high`, `medium`, `low` |
| `false-positive` | `false_positive`, `false-positives`, `false_positives`, `possible-false-positive`, `possible_false_positive`, `possible-false-positives`, `possible_false_positives`, `fp` | `possible-false-positive` or `likely-true-positive` |
| `priority` | `prio` | `P0`, `P1`, `P2`, `P3` |
| `rule` | `rule_id` | Exact rule identifier (e.g. `RUST_PROD_UNWRAP`) |

---

## 5. Multi-Facet Filtering Flags

All filter criteria compose with logical **AND**. After filtering in `handle_check`, `summary.errors` and `summary.warnings` are recomputed from the remaining findings before exit-code evaluation (`0` vs `2`).

| Flag | Match Behavior | Allowed Values / Format |
|---|---|---|
| `--rule <RULE>` | Exact rule ID match (case-insensitive) | Any rule ID (e.g. `RUST_PROD_UNWRAP`) |
| `--file <SUBSTR>` | Workspace-relative path substring match | Any path fragment (e.g. `crates/api/`) |
| `--directory <DIR>` | Directory exact match or prefix match (`<dir>/...`; alias `--dir`) | Directory path (e.g. `crates/core-runner`) |
| `--workspace <NAME>` | Workspace member / crate / package root match (case-insensitive) | Workspace member root (e.g. `crates/api`) |
| `--tool <TOOL>` | Originating analyzer (`ValueEnum`; `unsloppy` also matches legacy `deslop`) | `unsloppy`, `tokensave`, `deslopfy`, `deslop-please`, `antislop`, `custom-rule` |
| `--severity <SEV>` | Finding severity (`ValueEnum`) | `error`, `warning` |
| `--type <TYPE>` | Semantic finding category (`ValueEnum`) | `security`, `waiver`, `architecture`, `complexity`, `reliability`, `dead-code`, `hygiene` |
| `--complexity <BAND>` | Remediation complexity (`ValueEnum`) | `trivial`, `moderate`, `structural` |
| `--stage <STAGE>` | Pipeline stage (`ValueEnum`) | `pre-commit`, `post-build`, `pre-pr`, `review` |
| `--certainty <TIER>` | Heuristic confidence tier (`ValueEnum`) | `high`, `medium`, `low` |
| `--false-positives <POLICY>` | Possible false-positive policy (`ValueEnum`, default `include`) | `include`, `only`, `exclude` |

Scope and strictness flags on `unsloppy check`:
- `--changed`: Scan only uncommitted/untracked files from `git status --porcelain` (plus manifests).
- `--strict`: Treat warnings (not just errors) as exit code `2`.
- `--lang <LANG>`: Restrict scan to one language pack (`rust`, `go`, `typescript` / `ts`, `wire`).

---

## 6. JSON Shaping (`--fields` & `--sections`)

For token-efficient agent or CI consumption of `--format json` / `--format jsonl`, use `--fields` and `--sections`:

- **`--fields <CSV>`**: Keeps only the specified keys (in order) on each finding object (`finding_to_json`):
  Available finding keys: `rule_id`, `priority`, `priority_rank`, `type`, `tool`, `lang`, `language`, `layer`, `stage`, `complexity`, `certainty`, `possible_false_positive`, `false_positive_reason`, `severity`, `file`, `directory`, `workspace`, `line`, `what`, `why`, `fix`, `snippet`.
- **`--sections <CSV>`**: Keeps only the specified top-level JSON sections (`shape_top_level_json`):
  Available sections: `summary`, `facets`, `organized`, `by_file`, `batch_hints`, `concurrency_plan`, `findings`.

```bash
# Minimal JSON payload for an automated triage script
unsloppy check --json --sections summary,findings --fields rule_id,file,line,fix
```

---

## 7. Batch-Fix Plan Waves & Concurrency Schedule

When `human` output has at least one rule with `>= 2` actionable (non-likely-FP) findings, `render_batch_plan` appends a **Batch-Fix Plan** prioritized into waves:

- **Wave A · Blockers (`P0`/`P1`)**:
  - `P0`: `SEC_*`, `*UNSAFE*`, `*INJECTION*`, `*SECRET*`, `*EXPIRED_WAIVER*`, or `Layer::RuntimeD2` findings.
  - `P1`: All other `Severity::Error` findings.
- **Wave B · Cleanup & Style (`P2`/`P3`)**:
  - `P2`: Maintainability / architecture warnings (`*TOO_LONG*`, `*LONG_FILE*`, `*CYCLE*`, `*TANGLE*`, `*FIELD_LEAK*`, `*WIDE_DIRECTORY*`, `*SHALLOW*`, `*TIME_IN_TEST*`, `*LAYER*`, `*CLONE*`, `*DEAD*`, `*DUP*`).
  - `P3`: Remaining hygiene warnings.
- **Parallelism & Patch Classification**:
  - **`mechanical-replace`** (`parallel-safe`): `*DBG*`, `*CONSOLE*`, `*ALLOW_ATTR*`, `*TODO*` — strip or replace bottom-up (`lines_desc`) per file across disjoint files.
  - **`contextual-refactor`** (`parallel-safe`): inspect `±2` lines around each hit and refactor bottom-up per file.
  - **`structural-split`** (`sequential`): `*TOO_LONG*`, `*CYCLE*`, `*SHALLOW*`, `*LAYER*` — must run sequentially before parallel cleanups to avoid merge conflicts and import tangles.
- **`concurrency_plan` (JSON & `unsloppy plan`)**:
  - Isolates manifests (`Cargo.toml`, `Cargo.lock`, `deslop.toml`, `package.json`, `tsconfig.json`, `go.mod`, `go.sum`), module roots (`lib.rs`, `mod.rs`), and structural splits into **Wave 1 (`mode: "serial"`, `max_parallel: 1`)**.
  - Groups remaining disjoint files into **Wave 2 (`mode: "parallel"`)**, merging multi-rule files into a single exclusive shard (`shared_file_contention` hazard mitigated) so parallel subagents never race on the same file.

---

## 8. Exit Codes (`unsloppy check` & `unsloppy pre-commit`)

| Exit Code | Meaning |
|---:|---|
| `0` | Zero active `ERROR` findings (and zero `WARNING` findings if `--strict` is set; warnings without `--strict` exit `0`). |
| `1` | Invalid CLI arguments/flags, invalid configuration file, or `--out` file write error. |
| `2` | Active `ERROR` findings `> 0`, or `--strict` enabled with `WARNING` findings `> 0` (evaluated after `--rule`/`--severity`/etc. filters). |

---

## 9. CI & Hook Recipes

### GitHub Actions (Annotations + SARIF Code Scanning + Gate)

```yaml
name: unsloppy-verify
on:
  pull_request:
  push:
    branches: [main]

jobs:
  verify:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      security-events: write
    steps:
      - uses: actions/checkout@v4
      - name: Install unsloppy
        run: curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh
        env:
          UNSLOPPY_INSTALL_DIR: ${{ runner.temp }}/bin
      - name: Add unsloppy to PATH
        run: echo "${{ runner.temp }}/bin" >> "$GITHUB_PATH"
      - name: Run static checks (GitHub PR annotations)
        run: unsloppy check --strict --format github
      - name: Generate SARIF 2.1.0 report
        if: always()
        run: unsloppy check --out unsloppy.sarif
      - uses: github/codeql-action/upload-sarif@v3
        if: always()
        with:
          sarif_file: unsloppy.sarif
      - name: Run full verification gate
        run: unsloppy gate --phase pre-pr --strict --require-untainted --receipt .unsloppy/receipt.json
```

### GitLab CI (`.gitlab-ci.yml`)

```yaml
unsloppy:
  stage: test
  script:
    - curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh
    - export PATH="$HOME/.local/bin:$PATH"
    - unsloppy check --strict --out unsloppy-report.md
    - unsloppy gate --phase post-build --strict --require-untainted --receipt .unsloppy/receipt.json
  artifacts:
    when: always
    paths:
      - unsloppy-report.md
      - .unsloppy/receipt.json
```

### Pre-Commit Hooks

Use `unsloppy`'s built-in hook installer (supports Git, Claude Code, Codex, Cursor, and Antigravity):

```bash
# Preview then install Git pre-commit hook
unsloppy ai hooks --provider git --dry-run
unsloppy ai hooks --provider git
```

Or add a local `.pre-commit-config.yaml` hook entry:

```yaml
repos:
  - repo: local
    hooks:
      - id: unsloppy-pre-commit
        name: unsloppy pre-commit static check
        entry: unsloppy pre-commit --changed --strict
        language: system
        pass_filenames: false
```
