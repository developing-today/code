# Bill Split

Enter `split 42.50 3 18` to share a $42.50 bill among three people with an 18% tip. Two people pay $16.72 each and one pays $16.71. Together they pay exactly $50.15.

Use a dollar amount from `0` to `999999.99` (up to two decimal places), `1` to `100` people, and a whole tip percentage from `0` to `100`. Use a period for cents and omit currency and percent signs. The tip rounds once to the nearest cent, with half a cent rounded up. The largest and smallest shares differ by at most one cent. Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected). Invalid entries leave the previous split intact.

## Commands and snapshots

- `split <amount> <people> <tip_pct>` — compute total, tip, and per-person shares.
- `example` — load `split 42.50 3 18`.
- `reset` — clear the calculation and workspace state back to the initial prompt.
- `help` — display usage and workspace command help.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

`snapshot` emits a plain legacy command (for example `split 42.50 3 18`) when only a single default calculation is active, and encodes full workspace state with a tab-delimited, percent-encoded `ws1` header when presets, history, pins, or undo/redo entries are present. `restore` accepts both legacy `split ...` strings and `ws1` snapshots (up to 65,536 UTF-8 bytes), falling back to the initial empty state for invalid or unrecognized inputs.

## Platforms and manifest

Declared in `app.toml` (`id = "bill-split"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, web adapter route `/bill-split`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/bill-split-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"` and defines 16 `expect` checks)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```

With both Bill Split and Recipe Scaler web bundles built, run `node ../../examples/roc-web-wasm/test/portions.mjs` to exercise the browser ABI.
