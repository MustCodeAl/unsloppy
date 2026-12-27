# unsloppy check

> Run sub-second deterministic D0 static checks across Rust, Go, TypeScript, and UI files.
> Emits a visual score meter, inline diagnostics, and batch edit hints.
> More information: <https://mustcodeal-unsloppy.docs7.io/output-and-filtering>.

- Check only uncommitted git changes and fail on any warning or error:

`unsloppy check --changed --strict`

- Emit a zero-ANSI, rule-deduplicated diagnostic brief (`UNSLOPPY_REPORT v1`) for AI coding agents:

`unsloppy check --changed --strict --agent --verbose`

- Check an entire repository in another directory:

`unsloppy check --cwd {{path/to/repo}} --strict`

- Filter findings by severity or language pack:

`unsloppy check --severity {{error}} --lang {{rust}}`

- Render deduplicated box-framed rule cards with `What`/`Why`/`Fix`/`Meta` and code snippets:

`unsloppy check --verbose`

- Output findings as agent brief, SARIF 2.1, JSON, JSONL, Markdown, or GitHub annotations:

`unsloppy check --format {{agent|sarif|json|jsonl|md|github}}`

- Group findings by file, rule, or priority:

`unsloppy check --group-by {{file|rule|priority}}`
