# unsloppy

> Deterministic static linter, verification gate, and MCP server for Rust, Go, TypeScript, and web UI codebases.
> Runs 122 native D0 rules (Core, Twelve-Factor, UI/WCAG, 53 Rust/BeautifulRust/ANSSI, Go, TypeScript, Wire) plus cached optional companions.
> Some subcommands such as `check`, `gate`, `plan`, `mcp`, and `completions` have their own usage documentation.
> More information: <https://mustcodeal-unsloppy.docs7.io>.

- Run fast static verification on uncommitted git changes (strict mode fails on warnings):

`unsloppy check --changed --strict`

- Run static verification across the entire repository:

`unsloppy check`

- Generate an atomic Python batch-fix script for repeated findings:

`unsloppy plan --script python -o {{fix.py}}`

- Run the full post-build verification gate and write a taint-tracked receipt:

`unsloppy gate --phase {{post-build}} --strict --receipt {{.unsloppy/receipt.json}}`

- Inspect a verification receipt or diff base vs. head receipts for regressions:

`unsloppy inspect --diff {{base.json}} {{head.json}}`

- Prove all 122 native rules and receipt probes catch planted defects:

`unsloppy selftest`

- Check installed toolchains, `mr-boxington` (`mbx`), and optional companions:

`unsloppy doctor`

- Register the stdio MCP server across detected AI coding clients:

`unsloppy mcp install --provider {{all}} --dry-run`
