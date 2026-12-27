---
trigger: glob
globs: "**/*.go, **/*.ts, **/*.tsx, **/*.js, **/*.jsx"
description: Enforce unsloppy Go and TypeScript error handling, typing, and fast static verification.
---

# Go & TypeScript Guardrails (`unsloppy`)

- In Go, handle returned errors explicitly, avoid empty `catch`/discarded errors, and verify architecture boundaries with `unsloppy check --lang go --strict --format agent --verbose`.
- In TypeScript/JavaScript, avoid `any`, debug `console.log` noise, and silent catch blocks; verify with `unsloppy check --lang ts --strict --format agent --verbose`.
- After cross-language API or schema edits, run `unsloppy check --lang wire --strict --format agent --verbose`.
