# Coffee Brew Ratio & Extraction Planner

[Open Coffee Brew Ratio](https://id-launchpad.developing-today.workers.dev/try/#coffee-brew-ratio) or enter `brew 30 15`. The worked example - 30 g coffee at 1:15 - needs 450 g water, split into a 60 g bloom (twice the coffee weight) plus three pours of 130 g (`Water: 450 g`, `Bloom: 60 g`, `Pours: 130 g + 130 g + 130 g`).

## Brew calculation

Enter `brew <coffee-grams> <ratio-denominator>` with coffee as a whole number from `1` to `9999` grams and the ratio denominator as a whole number from `1` to `30` (`15` means `1:15`). The same ratio math serves pour-over, French press and espresso starting points:

- Total water is `coffee * ratio`.
- Bloom is twice the coffee weight, capped at total water (`bloom = min(coffee * 2, water)`), so ratios below `1:3` produce `Pours: 0 g + 0 g + 0 g` (for example, `brew 1 1` gives `Water: 1 g`, `Bloom: 1 g`, `Pours: 0 g + 0 g + 0 g`).
- After the bloom, the remaining water splits evenly across three pours, with any remainder gram added to the third pour (for example, `brew 10 16` gives `46 g + 46 g + 48 g`).
- Prefer `1:10` to `1:17` for filter coffee and `1:1` to `1:3` for espresso, blooming only filter brews.

## Commands and limits

Single-line commands are capped at 160 UTF-8 bytes; multiline input is rejected.

- `brew <grams> <ratio>` — compute water, bloom, and three-pour split.
- `example` — run the worked example (`brew 30 15`).
- `help` — show brew usage and workspace commands.
- `reset` — clear the calculation and workspace state.

Invalid commands keep the last valid brew in `snapshot` while clearing the displayed result lines until a valid command or `help` is entered.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Snapshots and hosts

Plain legacy snapshots (for example `brew 30 15`) are emitted for a single default-workspace calculation and remain accepted by `restore`. Non-default workspace state serializes with a `ws1` header and is accepted up to 65,536 UTF-8 bytes; invalid or oversized snapshots fall back to a fresh session.

Declared in `app.toml`: web route `/coffee-brew-ratio`, semantic default surface (`line_mode = true`), `purity = "pure"`, `permissions = []`, and supported hosts `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.
