# Verification Receipts & CI/CD Automation Cookbook

`unsloppy` is built around **honest verification**: a green CI job must never conceal skipped linters, missing tools, uncommitted files, silent test deletions, or newly introduced `unsafe`/capability surfaces.

For the complete JSON schema of `.unsloppy/receipt.json` (`schema_version = 1`), all 8 automatic taint triggers, every `D0`/`D1`/`D2` gate step ID, and waiver governance (`unsloppy waive`), see [`docs/RECEIPTS_AND_GATES.md`](RECEIPTS_AND_GATES.md). This cookbook focuses on **CI/CD pipelines, branch-diff PR gates, `mise` tasks, container CI, and local git hooks**.

---

## 1. Receipt Integrity & Proving the Harness Works (`unsloppy selftest`)

### Honest Gate Receipts (`--require-untainted`)

Running `unsloppy gate --receipt .unsloppy/receipt.json` atomically writes a tamper-evident JSON receipt recording `git_head`, `git_dirty`, `toolchain_versions`, `lockfile_hashes` (FNV-1a-64 hashes of `Cargo.lock`, `go.sum`, `bun.lock`, `package-lock.json`, `pnpm-lock.yaml`), `verified_steps`, `failed_steps`, `degraded_steps`, `skipped_steps`, `assumptions` (`waived_count`, `expired_waivers`, `allow_attributes`, `unsafe_blocks`, `ffi_externs`, `inline_asm`, `capabilities`), `audit`, and `tests` (`passed`, `ignored`).

Any skipped step (`--skip` / `--only`), missing tool (`DEGRADED`), dirty working tree, active/expired waiver, or production `unsafe`/FFI/inline-asm marks `tainted: true`. In CI and pre-push gates, pass `--strict --require-untainted` (or `--fail-on-taint` on `unsloppy post-build` / `unsloppy pre-pr`) to exit `2` whenever a receipt is tainted:

```bash
unsloppy gate --phase pre-pr --strict --require-untainted --receipt .unsloppy/receipt.json
```

### Proving Every Rule Fires (`unsloppy selftest`)

Before trusting a fresh CI image or binary release, run `unsloppy selftest` to write paired broken and clean fixtures in a temporary scratch folder and prove all **101** probes (**11** `CORE_*` + **54** Rust + **18** Go + **11** TypeScript + **4** Wire + **3** receipt regression probes) catch their planted defects with zero false positives:

```bash
unsloppy selftest
unsloppy selftest --json
```

---

## 2. Branch-Diff PR Gate (`unsloppy inspect --diff`)

Compare a base-branch receipt against a PR head receipt to catch regressions that single-snapshot checks miss:

```bash
unsloppy inspect --diff base-receipt.json .unsloppy/receipt.json
unsloppy inspect --diff base-receipt.json .unsloppy/receipt.json --json
```

`unsloppy inspect --diff` exits `2` (`REGRESSION DETECTED`) whenever `head` introduces:
- Any failing gate step (`!head.failed_steps.is_empty()`).
- A `CLEAN` → `TAINTED` transition (`!base.tainted && head.tainted`).
- More active/expired waivers, `#[allow]` attributes, `unsafe` blocks, `extern` FFI boundaries, or inline assembly.
- More skipped or degraded gate steps, or more static audit errors/warnings.
- **Test shrinkage**: `head.tests.passed < base.tests.passed` (silent test deletion) or `head.tests.ignored > base.tests.ignored` (`#[ignore]` creep).
- **New runtime capability surfaces**: `exec`, `network`, `ffi_cgo`, or `dynamic_eval` absent in `base`.

---

## 3. GitHub Actions Recipes

### 3.1 PR Annotations, SARIF Code Scanning & Untainted `pre-pr` Gate

```yaml
name: unsloppy-verify

on:
  pull_request:
  push:
    branches: [main]

permissions:
  contents: read

jobs:
  verify:
    runs-on: ubuntu-latest
    permissions:
      contents: read
      security-events: write
    steps:
      - name: Checkout repository
        uses: actions/checkout@v4

      - name: Install Rust 1.100+
        uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy

      - name: Install unsloppy & D1 toolchain
        run: |
          curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh
          echo "$HOME/.local/bin" >> "$GITHUB_PATH"
          cargo install --locked cargo-deny cargo-shear cargo-nextest deslop-please deslopfy cargo-audit

      - name: Prove unsloppy rule harness (101/101)
        run: unsloppy selftest

      - name: Run D0 static checks (GitHub PR annotations)
        run: unsloppy check --strict --format github

      - name: Generate SARIF 2.1.0 report
        if: always()
        run: unsloppy check --out unsloppy.sarif

      - name: Upload SARIF to GitHub Code Scanning
        if: always()
        uses: github/codeql-action/upload-sarif@v3
        with:
          sarif_file: unsloppy.sarif

      - name: Verify AI harness sync (zero drift from ai/)
        run: unsloppy ai sync --check

      - name: Run full pre-pr verification gate
        run: unsloppy gate --phase pre-pr --strict --require-untainted --receipt .unsloppy/receipt.json

      - name: Upload verification receipt artifact
        if: always()
        uses: actions/upload-artifact@v4
        with:
          name: unsloppy-receipt
          path: .unsloppy/receipt.json
```

### 3.2 Base vs. Head Receipt Regression Diff on Pull Requests

Pair a `main`-branch workflow that uploads `base-receipt.json` (or build `base-receipt` directly from `github.base_ref` in CI) with `unsloppy inspect --diff`:

```yaml
name: unsloppy-receipt-diff

on:
  pull_request:

permissions:
  contents: read

jobs:
  receipt-diff:
    runs-on: ubuntu-latest
    steps:
      - name: Checkout PR head
        uses: actions/checkout@v4
        with:
          path: head
          fetch-depth: 0

      - name: Checkout PR base
        uses: actions/checkout@v4
        with:
          ref: ${{ github.event.pull_request.base.sha }}
          path: base

      - name: Install Rust & unsloppy
        uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - run: |
          curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh
          echo "$HOME/.local/bin" >> "$GITHUB_PATH"

      - name: Generate base receipt
        working-directory: base
        run: unsloppy gate --phase post-build --receipt ../base-receipt.json

      - name: Generate head receipt
        working-directory: head
        run: unsloppy gate --phase pre-pr --strict --receipt ../head-receipt.json

      - name: Block silent regressions, test shrinkage, or capability creep
        run: unsloppy inspect --diff base-receipt.json head-receipt.json
```

---

## 4. GitLab CI Pipeline

```yaml
stages:
  - verify

unsloppy_gate:
  stage: verify
  image: rust:1-bookworm
  variables:
    CARGO_HOME: "$CI_PROJECT_DIR/.cargo-cache"
    UNSLOPPY_COLOR: "never"
  cache:
    key: "${CI_COMMIT_REF_SLUG}-unsloppy-v0.6.0"
    paths:
      - .cargo-cache/bin/
      - .cargo-cache/registry/
      - .cargo-cache/git/
      - target/
  before_script:
    - export PATH="$CARGO_HOME/bin:$PATH"
    - rustup component add rustfmt clippy
    - |
      if ! command -v unsloppy >/dev/null 2>&1; then
        cargo install --git https://github.com/MustCodeAl/unsloppy.git --tag v0.6.0 --locked cli-app
      fi
    - unsloppy --version
  script:
    - unsloppy doctor || true
    - unsloppy check --strict --out unsloppy.sarif
    - unsloppy ai sync --check
    - unsloppy gate --phase post-build --strict --require-untainted --receipt .unsloppy/receipt.json
  artifacts:
    when: always
    paths:
      - .unsloppy/receipt.json
      - unsloppy.sarif
    reports:
      sast: unsloppy.sarif
```

---

## 5. `mise.toml` Task Templates

Drop these tasks into any project's `mise.toml` so developers and CI invoke identical commands:

```toml
[env]
UNSLOPPY_COLOR = "auto"

[tasks."unsloppy:check"]
description = "Run fast D0 static audit on changed files"
run = "unsloppy check --changed --strict"

[tasks."unsloppy:gate"]
description = "Run post-build D0+D1 gate and write verification receipt"
run = "unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json"

[tasks."unsloppy:pre-pr"]
description = "Run full pre-pr D0+D1+D2 gate requiring an untainted receipt"
run = "unsloppy gate --phase pre-pr --strict --require-untainted --receipt .unsloppy/receipt.json"

[tasks."unsloppy:ai-check"]
description = "Verify generated agent rules, skills, and manifests match ai/"
run = "unsloppy ai sync --check"

[tasks.ci]
description = "Full CI verification pipeline"
depends = ["unsloppy:ai-check", "unsloppy:pre-pr"]
```

---

## 6. Local Git Hooks (`pre-commit` & `pre-push`)

### Idempotent `pre-commit` via `unsloppy ai hooks`

Install a fast sub-second `pre-commit` hook that preserves any existing hook logic:

```bash
unsloppy ai hooks --provider git --dry-run
unsloppy ai hooks --provider git
```

This writes `.git/hooks/pre-commit` (`0o755`) invoking `unsloppy check --changed --strict`.

### Strict `pre-push` Gate (`.git/hooks/pre-push`)

To require an untainted `post-build` receipt before pushing to a remote, create `.git/hooks/pre-push`:

```sh
#!/usr/bin/env sh
set -eu
if ! command -v unsloppy >/dev/null 2>&1; then
  echo "error: unsloppy is not installed; install via https://github.com/MustCodeAl/unsloppy" >&2
  exit 1
fi
unsloppy gate --phase post-build --strict --require-untainted --receipt .unsloppy/receipt.json
```

Remember: commit or stash tracked edits before pushing so `git_dirty` is `false` and the receipt is untainted.

---

## 7. Docker / Container CI Pattern

For reproducible air-gapped or multi-stage container builds:

```dockerfile
FROM rust:1-slim-bookworm AS verifier
RUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates pkg-config \
    && rm -rf /var/lib/apt/lists/*
RUN cargo install --git https://github.com/MustCodeAl/unsloppy.git --tag v0.6.0 --locked cli-app
WORKDIR /workspace
COPY . .
ENV NO_COLOR=1
RUN unsloppy check --strict --color never \
    && unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json
```

Note: Do not leave `.unsloppy/receipt.json` out of `.gitignore` if you run `unsloppy gate --require-untainted` locally—having an untracked `.unsloppy/receipt.json` in a repo without ignoring `.unsloppy/` marks `git_dirty: true`!

---

## 8. Terminal-Native Coloring & Styling

`unsloppy` formats human-readable terminal output (`check`, `gate`, `doctor`, `inspect`, `mcp status`, `mcp install`) using **standard ANSI 16-color SGR codes** via `anstream` + `anstyle` (red, green, yellow, cyan, bold, dim) with **zero hardcoded RGB/hex colors**, adapting automatically to your terminal's light or dark theme:

- **TTY detection**: Colors are enabled on interactive terminals and automatically stripped when piped or redirected (`--color auto` default).
- **Disable colors**: `NO_COLOR=1`, `CLICOLOR=0`, `TERM=dumb`, `UNSLOPPY_COLOR=never`, or `--color never`.
- **Force colors when piped**: `CLICOLOR_FORCE=1`, `FORCE_COLOR=1`, `UNSLOPPY_COLOR=always`, or `--color always` (for example, `unsloppy doctor --color always | less -R`).
- **Machine formats**: `--json`, `--jsonl`, `--sarif`, `--tsv`, `--compact`, and `--github` always emit clean, unstyled output.
