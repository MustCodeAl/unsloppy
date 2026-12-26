# unsloppy mcp

> Run the `rmcp 3.17` stdio MCP server (15 tools, 6 guided prompts) or manage registrations across 46 AI clients.
> Powered by `mcp-dock-lib-rs`. Waivers remain CLI-only and are intentionally blocked over MCP.
> More information: <https://mustcodeal-unsloppy.docs7.io/mcp-server>.

- Start the stdio JSON-RPC 2.0 MCP server:

`unsloppy mcp`

- Preview auto-detected MCP registration across all supported AI clients:

`unsloppy mcp install --provider all --dry-run`

- Install the MCP server for a specific client:

`unsloppy mcp install --provider {{antigravity|claude|codex|cursor}}`

- Print ready-to-paste client configuration snippets:

`unsloppy mcp print --client {{all|antigravity|claude|codex|cursor|vscode|zed}}`

- Check registration health and drift across clients:

`unsloppy mcp status`
