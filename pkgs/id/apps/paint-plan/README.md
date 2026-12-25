# Paint Plan

Open [Paint Plan](https://id-launchpad.developing-today.workers.dev/try/#paint-plan) or enter `paint 420 2 350 10` in a line-based host. Covering 420 square feet twice with 10% extra takes 924 square feet of coverage. At 350 square feet per can, buy 3 cans, with 126 square feet of coverage left.

Use matching units for total surface area and coverage per can, such as square feet or square meters. Use the coverage rate on your paint label. Enter each area from `0.01` to `999999.99` with at most two decimal places, `1` to `10` whole coats, and an extra allowance from `0` to `100` in whole percentage points. Inputs are single-line and limited to 160 UTF-8 bytes (multiline input is rejected).

The app multiplies before rounding up to whole cans. Even a fractional excess beyond an exact multiple of the can size counts. Coverage displayed can have up to four decimal places. Unused coverage is measured after the extra allowance.

## Commands and snapshots

- `paint <area> <coats> <coverage> <extra_pct>` — compute cans to buy, total area with extra, and remaining coverage.
- `example` — load `paint 420 2 350 10`.
- `reset` — clear the calculation and workspace state back to the initial prompt.
- `help` — display usage and workspace command help.

`snapshot` saves the most recent valid calculation in normalized form (`paint <area> <coats> <coverage> <extra>`, with area and coverage formatted to two decimal places). `restore` replays snapshot strings starting with `paint ` and falls back to the initial empty state otherwise (workspace presets, history, and pins are not encoded in `snapshot`). Rejected inputs hide calculation output lines while keeping the last valid saved fields intact.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

## Platforms and manifest

Declared in `app.toml` (`id = "paint-plan"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/paint-plan`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/paint-plan-web.wasm"`
- **Purity, permissions & tests:** `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"` with no network requests and defines 21 inline `expect` checks)

## Checks

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory.

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
