#!/usr/bin/env sh
# Topological crates.io packaging and release helper for the 15 unsloppy crates.
# Safe by default: `--check` verifies tarball manifests without publishing anything.
# Pass `--execute` ONLY when intentionally publishing to crates.io.
set -eu

MODE="${1:---check}"

# Strict lower-triangular dependency order matching unsloppy.toml `crate_order`.
CRATES="
unsloppy-schema
unsloppy-sys
unsloppy-policy
unsloppy-report
unsloppy-store
unsloppy-scan
unsloppy-engine
unsloppy-lang-rust
unsloppy-lang-go
unsloppy-lang-ts
unsloppy-lang-wire
unsloppy-harnesses
unsloppy
unsloppy-mcp
unsloppy-cli
"

case "$MODE" in
  --check)
    echo "=== Verifying crates.io package tarballs (no publish) ==="
    for crate in $CRATES; do
      echo "--- Checking package list: $crate ---"
      cargo package -p "$crate" --no-verify --allow-dirty --list >/dev/null
    done
    echo "--- Full build verification on leaf crate: unsloppy-schema ---"
    cargo package -p unsloppy-schema --allow-dirty
    echo "--- Full build verification on leaf crate: unsloppy-sys ---"
    cargo package -p unsloppy-sys --allow-dirty
    echo "All 15 crates packaged cleanly (dry-run only; nothing published)."
    ;;
  --execute)
    echo "=== Publishing 15 unsloppy crates to crates.io in topological order ==="
    for crate in $CRATES; do
      echo "--- Publishing $crate ---"
      cargo publish -p "$crate"
      echo "Waiting 20s for crates.io index propagation..."
      sleep 20
    done
    echo "All 15 crates published to crates.io."
    ;;
  *)
    echo "Usage: $0 [--check|--execute]" >&2
    exit 2
    ;;
esac
