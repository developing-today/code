# Coffee Brew Ratio & Extraction Planner

[Open Coffee Brew Ratio](https://id-launchpad.developing-today.workers.dev/try/#coffee-brew-ratio) or enter `brew 30 15`. The filed worked example - 30 g coffee at 1:15 - needs 450 g water, split into a 60 g bloom (twice the coffee weight) plus three pours of 130 g.

Enter coffee in whole grams (1-9999) and the ratio denominator as a whole number (1-30; 15 means 1:15). The same ratio math serves pour-over, French press and espresso starting points; after the bloom the remaining water splits into three pours, with any remainder gram landing in the last pour. Ratios below 1:3 leave less water than the bloom, so the pours read 0 g and the bloom is capped by the total in practice - prefer 1:10 to 1:17 for filter coffee and 1:1 to 1:3 for espresso, blooming only filter brews.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `brew 30 15`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.
