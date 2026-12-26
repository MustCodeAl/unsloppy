# unsloppy gate

> Run a multi-layer verification gate (D0 static + D1 compiler/tests/docs/deny + D2 deep checks) and emit a receipt.
> Marks skipped checks, waivers, or dirty trees as `DEGRADED` or `TAINTED` instead of hiding them.
> More information: <https://mustcodeal-unsloppy.docs7.io/receipts-and-gates>.

- Run the post-build verification gate strictly:

`unsloppy gate --phase post-build --strict`

- Run the post-build gate and write a JSON verification receipt:

`unsloppy gate --phase post-build --strict --receipt {{.unsloppy/receipt.json}}`

- Run the fast pre-commit static gate:

`unsloppy gate --phase pre-commit --strict`

- Run the full pre-PR gate including deeper checks:

`unsloppy gate --phase pre-pr --strict --receipt {{.unsloppy/receipt.json}}`

- Diff two verification receipts to block regressions in CI:

`unsloppy inspect --diff {{base.json}} {{head.json}}`
