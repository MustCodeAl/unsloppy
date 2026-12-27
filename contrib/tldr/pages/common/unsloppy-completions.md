# unsloppy completions

> Generate shell completions, IDE/terminal completion specs, and Warp Workflows for `unsloppy`.
> Powered by `usage-rs`, `usage-ide-completions`, and `usage-mcp-bridge`.
> More information: <https://mustcodeal-unsloppy.docs7.io/install-and-lifecycle>.

- Generate Zsh completions:

`unsloppy completions zsh > {{~/.zfunc/_unsloppy}}`

- Generate Bash, Fish, Elvish, or PowerShell completions:

`unsloppy completions {{bash|fish|elvish|powershell}}`

- Generate Warp Terminal (`Fig.Spec` TypeScript) completions:

`unsloppy completions warp > {{unsloppy.ts}}`

- Generate Microsoft Inshellisense completions (TypeScript or JSON):

`unsloppy completions {{inshellisense|inshellisense-json}}`

- Generate Carapace YAML or Nushell completions:

`unsloppy completions {{carapace|nushell}}`

- Generate Warp Workflows YAML:

`unsloppy completions warp-workflows > {{~/.warp/workflows/unsloppy.yaml}}`

- Generate MCP tool JSON schema or Rust MCP server modules (`rmcp` / `rust-mcp-sdk`):

`unsloppy completions {{mcp-schema|mcp-rmcp|mcp-rust-sdk}}`
