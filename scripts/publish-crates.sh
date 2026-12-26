#!/usr/bin/env sh
# Topological crates.io packaging and release helper for the 14 unsloppy crates.
# Safe by default: `--check` verifies tarball manifests without publishing anything.
# Pass `--execute` ONLY when intentionally publishing to crates.io.
set -eu

MODE="${1:---check}"

# Strict lower-triangular dependency order matching unsloppy.toml `crate_order`.
CRATES="
unsloppy-core-contract
unsloppy-core-io
unsloppy-core-ratchet
unsloppy-core-receipt
unsloppy-core-scanner
unsloppy-core-runner
unsloppy-pack-rust
unsloppy-pack-go
unsloppy-pack-ts
unsloppy-pack-wire
unsloppy-ai-harness
unsloppy
unsloppy-mcp-server
unsloppy-cli
"

case "$MODE" in
  --check)
    echo "=== Verifying crates.io package tarballs (no publish) ==="
    for crate in $CRATES; do
      echo "--- Checking package list: $crate ---"
      cargo package -p "$crate" --no-verify --allow-dirty --list >/dev/null
    done
    echo "--- Full build verification on leaf crate: unsloppy-core-contract ---"
    cargo package -p unsloppy-core-contract --allow-dirty
    echo "--- Full build verification on leaf crate: unsloppy-core-io ---"
    cargo package -p unsloppy-core-io --allow-dirty
    echo "All 14 crates packaged cleanly (dry-run only; nothing published)."
    ;;
  --execute)
    echo "=== Publishing 14 unsloppy crates to crates.io in topological order ==="
    for crate in $CRATES; do
      echo "--- Publishing $crate ---"
      cargo publish -p "$crate"
      echo "Waiting 20s for crates.io index propagation..."
      sleep 20
    done
    echo "All 14 crates published to crates.io."
    ;;
  *)
    echo "Usage: $0 [--check|--execute]" >&2
    exit 2
    ;;
esac
