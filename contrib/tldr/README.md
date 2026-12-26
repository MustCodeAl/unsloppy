# tldr-pages entries for `unsloppy`

Draft [tldr-pages](https://github.com/tldr-pages/tldr) entries for `unsloppy` and its core subcommands (`check`, `gate`, `plan`, `mcp`, `completions`).

## Pages

All pages live in `pages/common/`:

| File | Command |
| --- | --- |
| `unsloppy.md` | top-level overview and most common commands |
| `unsloppy-check.md` | `unsloppy check` static analysis & formatting |
| `unsloppy-gate.md` | `unsloppy gate` verification phases & receipts |
| `unsloppy-plan.md` | `unsloppy plan` batch remediation & `--script` |
| `unsloppy-mcp.md` | `unsloppy mcp` stdio server & 46-client installer |
| `unsloppy-completions.md` | `unsloppy completions` shell, Warp, Inshellisense, Carapace & Nushell specs |

## Local Install (`tealdeer`)

Copy these pages (with `.page.md` suffix for `tealdeer >= 1.7`) into your `tealdeer` custom pages directory (`tldr --show-paths`) so `tldr unsloppy` works immediately offline:

```sh
custom_dir="$(tldr --show-paths | awk -F': ' '/Custom pages dir/{print $2}' | awk '{print $1}')"
mkdir -p "$custom_dir"
for f in contrib/tldr/pages/common/*.md; do
  cp "$f" "$custom_dir/$(basename "$f" .md).page.md"
done
```

## Lint

```sh
bunx tldr-lint contrib/tldr/pages
```
