#!/usr/bin/env sh
set -eu
MODE="${1:-stop}"
INPUT="$(cat 2>/dev/null || true)"
TARGET_CWD="$(printf '%s' "$INPUT" | sed -n 's/.*"cwd"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
if [ -n "$TARGET_CWD" ] && [ -d "$TARGET_CWD" ]; then
  cd "$TARGET_CWD"
fi
if ! command -v unsloppy >/dev/null 2>&1; then
  printf '{}\n'
  exit 0
fi
case "$MODE" in
  session-start|SessionStart)
    if [ -f ".unsloppy/crate-context.md" ]; then
      printf '{"injectSteps":[{"userMessage":"unsloppy workspace context is ready at .unsloppy/crate-context.md. Prefer unsloppy_check/unsloppy_dsm MCP tools and keep parallel subagents read-only for receipts."}]}\n'
    else
      printf '{}\n'
    fi
    ;;
  post-edit|PostToolUse)
    unsloppy check --changed >/dev/null 2>&1 || true
    printf '{}\n'
    ;;
  stop|Stop)
    if unsloppy check --changed --strict --format agent --verbose >/dev/null 2>&1; then
      printf '{}\n'
    else
      printf '{"decision":"continue","reason":"unsloppy check --changed --strict --format agent --verbose reported findings. Run unsloppy check --changed --strict --format agent --verbose (or unsloppy_check) and fix errors before finishing."}\n'
    fi
    ;;
  *)
    printf '{}\n'
    ;;
esac
