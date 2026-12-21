# Paint Plan

Open [Paint Plan](https://id-launchpad.developing-today.workers.dev/try/#paint-plan) or enter `paint 420 2 350 10` in a line-based host. Covering 420 square feet twice with 10% extra takes 924 square feet of coverage. At 350 square feet per can, buy 3 cans, with 126 square feet of coverage left.

Use matching units for total surface area and coverage per can, such as square feet or square meters. Use the coverage rate on your paint label. Enter each area from 0.01 to 999999.99 with at most two decimal places, 1 to 10 whole coats, and an extra allowance from 0 to 100 in whole percentage points.

The app multiplies before rounding up to whole cans. Even a fractional excess beyond an exact multiple of the can size counts. Coverage displayed can have up to four decimal places. Unused coverage is measured after the extra allowance.

The WebAssembly, world and line hosts use the same Roc logic. `example` shows the figures above and `reset` clears the plan. A snapshot is the most recent valid command in normalized form. The app uses no network services.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

