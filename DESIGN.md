# unsloppy Visual System (`DESIGN.md`)

Visual specification for `unsloppy`'s terminal output and browser workbench (`ai/ui/unsloppy-workbench.html`).

## 1. Visual Direction
- **Archetype**: Precision engineering console built around scan speed, high-contrast status pills, and tabular alignment.
- **UI Constraints**:
  - No decorative glow blobs, mesh gradients, or gradient hero banners.
  - Hairline `1px` borders on flat panels; elevation shadows reserved for dialogs and transient toasts.
  - Two-step corner radius (`6px` containers/buttons, `3px` inline tags).
  - Every visible control executes a real command, filter, or export action.

## 2. Palette Tokens
- **Dark Surface (Default)**: Canvas `#111214`, Panel `#17191c`, Recessed `#0d0e10`, Hairline `rgba(255,255,255,0.10)`.
- **Light Surface**: Canvas `#f5f5f2`, Panel `#ffffff`, Recessed `#ecece8`, Hairline `rgba(17,18,20,0.12)`.
- **Brand Accent**: Signal Teal `#0ea5e9` (dark) / `#0369a1` (light) for primary actions, active navigation rails, and focus outlines.
- **Status Ink**: Pass `#22c55e` / `#15803d`, Warn `#eab308` / `#b45309`, Error `#f43f5e` / `#be123c` reserved strictly for verification verdicts.
- **Terminal ANSI**: Standard 16-color palette only (`anstyle`/`anstream`), honoring `NO_COLOR`, `CLICOLOR`, `--color`, and TTY detection.

## 3. Typography & Interaction
- **UI Sans**: System grotesque (`-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif`), `13px-14px` body, `<= 72ch` prose width.
- **Technical Mono**: `ui-monospace, SFMono-Regular, Menlo, Consolas, monospace` with `font-variant-numeric: tabular-nums` for scores, durations, line numbers, and rule IDs.
- **Accessibility**: Visible `:focus-visible` outlines, keyboard shortcuts (`1`-`6` views, `/` filter, `Esc` close), and responsive reflow from `>= 860px` sidebar down to `360px` narrow side panes.
