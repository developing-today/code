# Compost Ratio Calculator

Estimates a pile's combined carbon-to-nitrogen (C:N) ratio by volume, lists typical published material ratios, balances piles toward 30:1, and proportionally scales mixes with `id-ratio-recipe` (`Batch.allocate_reduced`). Built on `id-utility-kit` for presets, undo/redo, bounded history, pinned A/B comparison, exports (`csv`, `md`, `json`, `graph`), and escape-free ASCII views (`<= 78` columns, no `0x1B` bytes).

## Commands

- `mix <material> <parts> ...` — volume-weighted C:N ratio (example: `mix grass 2 leaves 1`).
- `materials` — list all 8 greens/browns with published C:N ratios.
- `scale <total-parts>` — allocate a target batch total across the active mix materials with exact integer remainders.
- `balance` — estimate extra parts of dry leaves (`60:1`) or grass (`19:1`) toward the 30:1 target.
- `preset <1-4|name>` — load built-in domain preset (`balanced`, `kitchen`, `coffee`, `autumn`) or a saved preset.
- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage saved presets.
- `history [clear]` — inspect or clear the bounded mix history ring.
- `pin [a|b|clear]` / `compare` — pin two mixes and compare C:N deltas side by side.
- `undo` / `redo` — step backward or forward across active snapshots.
- `export csv|md|json|graph` — export workspace state.
- `example`, `reset`, `help` — standard actions.
