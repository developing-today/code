# Unit Price

Compare two prices for the same product. Enter a package price in dollars and its size, then do the same for the second package. Match units first. A 12-ounce box for $3.75 and a 24-ounce box for $6.50 cost $0.3125 and $0.2708 per ounce, respectively.

Open [Everyday apps](https://id-launchpad.developing-today.workers.dev/try/#unit-price) or enter `compare 3.75 12 6.50 24` on the line-based host. The `example` and `reset` commands work across hosts.

Prices use cents and sizes use thousandths. Cross multiplication chooses the lower unit price before rounding to four decimal places. Enter a price from 0 to 999999.99 and a size from 0.001 to 999999.999. The app makes no network requests.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare` (standalone 1-word `compare` shows pinned A/B slots; `compare <price_a> <size_a> <price_b> <size_b>` compares package prices)
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `compare 3.75 12.000 6.50 24.000`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header.
