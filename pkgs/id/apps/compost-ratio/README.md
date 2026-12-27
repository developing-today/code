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

## Manifest, Build, and Test

- **App ID & Route:** `compost-ratio` (`name = "Compost Ratio Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/compost-ratio"`, `wasm_bundle = "web/compost-ratio-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Tests & Build:** `roc test core/main.roc` (21 inline `expect` tests in `core/App.roc`), `bash program/build.sh`, `bash web/build.sh`, and `bash stdio/build.sh` (from `pkgs/id/apps/compost-ratio/`).
