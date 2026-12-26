# unsloppy plan

> Build a wave-ordered remediation plan or generate an atomic batch-fix script from `unsloppy check` findings.
> Generated scripts preview unified diffs by default and apply changes atomically with `--apply`.
> More information: <https://mustcodeal-unsloppy.docs7.io/output-and-filtering>.

- Print a wave-ordered remediation plan in the terminal:

`unsloppy plan`

- Generate a Python batch-fix script to stdout or a file:

`unsloppy plan --script python -o {{fix.py}}`

- Generate a Node/Bun, POSIX shell, or agent-prompt remediation artifact:

`unsloppy plan --script {{node|shell|prompt}}`

- Restrict the script to safe mechanical transforms or blockers only:

`unsloppy plan --script python --script-scope {{mechanical-only|blockers-only}}`

- Target a single rule ID:

`unsloppy plan --script python --rule {{RUST_ALLOW_WITHOUT_REASON}}`
