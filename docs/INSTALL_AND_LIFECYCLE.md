# Installation, Lifecycle & `deslop` Migration Guide

`unsloppy` targets **Rust 1.100+** (`edition = "2024"`, `style_edition = "2024"`), uses your **system-installed `rustc`** without a pinned `rust-toolchain.toml`, manages self-upgrades and uninstallation via `unsloppy install` / `upgrade` / `uninstall`, generates shell completions and man pages via `usage-rs 7.6`, and provides backward-compatible migration from legacy `deslop`.

---

## 1. System `rustc` & Toolchain Probing

- **No `rust-toolchain.toml` download**: `unsloppy` intentionally does not ship a pinned `rust-toolchain.toml`, so `cargo install` and `cargo build` use your system Rust toolchain (`1.100+`).
- **`probe_system_tool` isolation**: When `unsloppy doctor` probes Rust tools (`crates/core-io/src/exec.rs`), `probe_system_tool` strips `RUSTUP_TOOLCHAIN` and `MISE_RUST_VERSION` from the child environment and executes the probe inside `std::env::temp_dir()` first so repo-local `rust-toolchain.toml` files do not hijack system tool detection.

---

## 2. Installation Routes

### Route 1: `scripts/install.sh` (Recommended One-Liner)

```sh
curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh
```

`scripts/install.sh` executes the following fallback cascade:
1. If `UNSLOPPY_METHOD=mise`, or `UNSLOPPY_METHOD=auto` and `mise` is on `PATH`, runs `mise use -g github:${UNSLOPPY_REPO}` (or `@${UNSLOPPY_VERSION}`).
2. Otherwise detects OS/arch for prebuilt GitHub Release tarballs:
   - `Darwin/arm64` / `Darwin/aarch64` → `aarch64-apple-darwin` (`.tar.gz`)
   - `Darwin/x86_64` → `x86_64-apple-darwin` (`.tar.gz`)
   - `Linux/x86_64` → `x86_64-unknown-linux-gnu` (`.tar.gz`)
   - `Linux/aarch64` / `Linux/arm64` → `aarch64-unknown-linux-gnu` (`.tar.gz`)
3. Downloads `unsloppy-${tag}-${triple}.tar.gz` and `SHA256SUMS`, verifies the SHA-256 digest via `sha256sum` or `shasum -a 256`, and installs `unsloppy` (`0755`) into `${UNSLOPPY_INSTALL_DIR}`.
4. If no release binary matches the platform or download fails and `cargo` is installed, falls back to `cargo install --git https://github.com/${REPO}.git --locked cli-app`.

#### `scripts/install.sh` Environment Variables

| Variable | Default | Description |
|---|---|---|
| `UNSLOPPY_REPO` | `MustCodeAl/unsloppy` | GitHub repository slug (`owner/repo`) |
| `UNSLOPPY_INSTALL_DIR` | `${HOME}/.local/bin` | Destination directory for standalone archive installs |
| `UNSLOPPY_VERSION` | `latest` | Target release tag (`v0.6.0` or `0.6.0`; `v` prefix normalized automatically) |
| `UNSLOPPY_METHOD` | `auto` | Set to `mise` to require `mise`, or non-`mise` (e.g. `archive`) to skip `mise` and download the release tarball |

### Route 2: `mise` Prebuilt Releases

```sh
mise use -g github:MustCodeAl/unsloppy
# Pin a specific version:
mise use -g github:MustCodeAl/unsloppy@v0.6.0
```

### Route 3: Cargo Install from Git or Local Checkout

The binary package inside the workspace is `crates/cli-app` (package name `cli-app`, emitting the `unsloppy` binary):

```sh
# Install tagged release from GitHub using system rustc (1.100+)
cargo install --git https://github.com/MustCodeAl/unsloppy.git --tag v0.6.0 --locked cli-app

# Or install from a local clone
cargo install --path crates/cli-app --locked
```

### Route 4: Manual GitHub Release Tarball + `SHA256SUMS`

Download the archive for your target triple and `SHA256SUMS` from GitHub Releases, verify checksums, and extract `unsloppy` onto your `PATH`:

```sh
TAG="v0.6.0"
TRIPLE="aarch64-apple-darwin"
ARCHIVE="unsloppy-${TAG}-${TRIPLE}.tar.gz"

curl -fsSLO "https://github.com/MustCodeAl/unsloppy/releases/download/${TAG}/${ARCHIVE}"
curl -fsSLO "https://github.com/MustCodeAl/unsloppy/releases/download/${TAG}/SHA256SUMS"
grep " ${ARCHIVE}$" SHA256SUMS | shasum -a 256 -c -
tar -xzf "${ARCHIVE}"
install -m 755 unsloppy "${HOME}/.local/bin/unsloppy"
```

---

## 3. Built-In Lifecycle Commands (`install`, `upgrade`, `uninstall`)

### `unsloppy install`

Installs/reinstalls the `unsloppy` binary and optionally wires AI/git hooks and MCP server registrations in one command:

```bash
unsloppy install --all --dry-run
unsloppy install --all
```

| Flag | Default | Effect |
|---|---|---|
| `--cwd <DIR>` | `.` | Target repository directory used when `--hooks` or `--all` is passed |
| `--method <METHOD>` | `auto` | `auto` (prefers `mise` if on `PATH`, else `cargo`), `mise`, `cargo`, or `archive` |
| `--version <TAG>` | _(latest)_ | Specific release tag (e.g. `v0.6.0`) |
| `--hooks` | `false` | Install verification hooks for detected AI clients and Git (`HookProvider::All`) |
| `--mcp` | `false` | Register the `unsloppy` MCP server at user scope across supported clients (`McpProvider::All`) |
| `--all` | `false` | Shorthand for `--hooks --mcp` |
| `--dry-run` | `false` | Preview planned commands and steps without modifying disk |
| `--json` | `false` | Emit structured JSON report |

### `unsloppy upgrade` (Alias: `unsloppy update`)

Checks GitHub Releases (using `gh release view` first, then the GitHub Releases API) and upgrades via the detected install method:

```bash
unsloppy upgrade --check
unsloppy update --dry-run
unsloppy upgrade --version v0.6.0 --force
```

| Flag | Default | Effect |
|---|---|---|
| `--cwd <DIR>` | `.` | Working directory for upgrade subprocesses |
| `--method <METHOD>` | `auto` | `auto` inspects `std::env::current_exe()`: `/mise/installs/` or `/.local/share/mise/` → `mise`, `/.cargo/bin/` or `\.cargo\bin\` → `cargo`, otherwise `archive` |
| `--version <TAG>` | _(latest)_ | Target release tag |
| `--check` | `false` | Compare running `CARGO_PKG_VERSION` against target release without installing |
| `--force` | `false` | Reinstall even when already on the target version |
| `--dry-run` | `false` | Preview upgrade steps without executing |
| `--json` | `false` | Emit structured JSON (`current`, `latest`, `method`, `update_available` on `--check`) |

### `unsloppy uninstall`

Removes the `unsloppy` binary (via `mise uninstall unsloppy`, `cargo uninstall cli-app`, or deleting the standalone archive binary) and optionally removes user-scope MCP registrations:

```bash
unsloppy uninstall --dry-run
unsloppy uninstall --all
```

| Flag | Default | Effect |
|---|---|---|
| `--cwd <DIR>` | `.` | Working directory |
| `--method <METHOD>` | `auto` | `auto`, `mise`, `cargo`, or `archive` |
| `--mcp` | `false` | Also remove user-scope `unsloppy` MCP registrations |
| `--all` | `false` | Remove both the binary and all user-scope MCP registrations |
| `--dry-run` | `false` | Preview planned removal actions without modifying disk |
| `--json` | `false` | Emit structured JSON report |

---

## 4. Shell Completions, Usage Spec & Man Page

`unsloppy` compiles its CLI with `usage-rs` `7.6` and supports both runtime completion generation and committed spec/man-page artifacts.

### Supported Shells (`unsloppy completions <SHELL>`)

| Shell Argument | Alias | Installation Command |
|---|---|---|
| `bash` | — | `unsloppy completions bash > ~/.local/share/bash-completion/completions/unsloppy` |
| `zsh` | — | `mkdir -p ~/.zfunc && unsloppy completions zsh > ~/.zfunc/_unsloppy` |
| `fish` | — | `unsloppy completions fish > ~/.config/fish/completions/unsloppy.fish` |
| `powershell` | `pwsh` | `unsloppy completions pwsh > unsloppy.ps1` |
| `elvish` | — | `unsloppy completions elvish > ~/.elvish/lib/unsloppy.elv` |

### Portable Usage KDL Spec & Man Page

- Print the Usage KDL spec at any time with `unsloppy spec` (alias `unsloppy usage`).
- Committed artifacts live at `completions/unsloppy.usage.kdl`, `man/man1/unsloppy.1`, and `docs/CLI_REFERENCE.md`.
- View the shipped man page locally:

```sh
man ./man/man1/unsloppy.1
```

---

## 5. Migrating from `deslop` to `unsloppy`

`unsloppy` includes built-in read fallbacks for legacy `deslop` artifacts so existing repositories continue working while you migrate incrementally.

### Compatibility & Rename Map

| Area | Legacy (`deslop`) | New (`unsloppy`) | Backward Compatibility |
|---|---|---|---|
| **CLI binary** | `deslop` | `unsloppy` | Update scripts, CI steps, hooks, and `mise.toml` tasks to invoke `unsloppy`. |
| **Cargo package** | `cli-app` (`--bin deslop`) | `cli-app` (`--bin unsloppy`) | `crates/cli-app/Cargo.toml` defines `[[bin]] name = "unsloppy"`. |
| **Project config** | `deslop.toml` | `unsloppy.toml` (or `.unsloppy/config.toml`, `.unsloppy.toml`) | `resolve_config_path` reads `deslop.toml` automatically if no `unsloppy*` config exists. |
| **State directory** | `.deslop/` (`receipt.json`, `waivers.json`, `baseline.json`, `crate-context.md`) | `.unsloppy/` (`receipt.json`, `waivers.json`, `baseline.json`, `crate-context.md`) | `resolve_state_file` falls back to `.deslop/<file>` when `.unsloppy/<file>` is absent. `unsloppy waive` updates `.deslop/waivers.json` only if it exists without `.unsloppy/waivers.json`; otherwise it writes `.unsloppy/waivers.json`. |
| **Environment vars** | `DESLOP_*` | `UNSLOPPY_*` | `env_var_with_legacy` and `env_flag_with_legacy` fall back to `DESLOP_<SUFFIX>` when `UNSLOPPY_<SUFFIX>` is unset. |
| **`mise.toml` table** | `[env] DESLOP_*` | `[settings.unsloppy]` or `[unsloppy]` + `[env] UNSLOPPY_*` | Both `UNSLOPPY_*` and `DESLOP_*` keys in `mise.toml` `[env]` are honored. |
| **Inline waivers** | `// deslop:allow <RULE> reason="..."` | `// deslop:allow <RULE> reason="..."` | `scan_file_lines` triggers on `deslop:allow ` (keep existing `// deslop:allow ...` inline comments during migration). |
| **Companion tools** | `deslop-please`, `cargo-deslopfy`, `.deslop-please.allow`, `deslopfy.toml`, `deslopfy-baseline.toml` | **Unchanged** | External companion projects keep their `deslop-please` and `deslopfy` names, rule prefixes (`DESLOP_PLEASE_*`, `DESLOPFY_*`), and config files. |

### Step-by-Step Migration Checklist

1. **Install `unsloppy` and remove old `deslop` binary (if separate)**:
   ```bash
   curl -fsSL https://raw.githubusercontent.com/MustCodeAl/unsloppy/main/scripts/install.sh | sh
   unsloppy --version
   ```
2. **Rename repository config & state directory**:
   ```bash
   git mv deslop.toml unsloppy.toml
   mkdir -p .unsloppy
   # Move any existing state files:
   for f in receipt.json waivers.json baseline.json crate-context.md; do
     [ -f ".deslop/$f" ] && git mv ".deslop/$f" ".unsloppy/$f"
   done
   ```
3. **Update environment variables in CI / shell profiles / `mise.toml`**:
   Replace `DESLOP_CONFIG`, `DESLOP_LANGUAGES`, `DESLOP_MAX_PROD_FILE_LINES`, `DESLOP_EXCLUDE_DIRS`, `DESLOP_DISABLED_RULES`, `DESLOP_RUST_*`, `DESLOP_GATE_TIMEOUT_SECS`, `DESLOP_DEEP_FINDINGS`, `DESLOP_SKIP_EXTERNAL_FINDINGS`, and `DESLOP_DISABLE_MBX` with their `UNSLOPPY_*` counterparts.
4. **Refresh git/AI hooks and MCP registrations**:
   ```bash
   unsloppy ai hooks --provider all
   unsloppy mcp install --provider all --scope user
   unsloppy mcp status
   ```
5. **Verify the migrated repository**:
   ```bash
   unsloppy config
   unsloppy doctor
   unsloppy check --strict
   unsloppy gate --phase post-build --strict --receipt .unsloppy/receipt.json
   ```
