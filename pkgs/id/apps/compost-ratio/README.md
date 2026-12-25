# Compost Ratio Calculator

A playable compost-balancing game wrapped around a C:N calculator. Balance 8 escalating piles into their target carbon-to-nitrogen band, or estimate a pile's combined C:N ratio by volume, list typical published material ratios, balance piles toward 30:1, and proportionally scale mixes with `id-ratio-recipe` (`Batch.allocate_reduced`). Built on `id-utility-kit` for presets, undo/redo, bounded history, pinned A/B comparison, exports (`csv`, `md`, `json`, `graph`), and escape-free ASCII views (`<= 78` columns, no `0x1B` bytes).

## Game

`play` starts the 8-pile campaign. Each pile starts with a heap of one material (for example 4 parts grass at 19:1) and names one material to add (leaves, 60:1); add the right number of volume parts to land the combined ratio inside the target band. Bands narrow as piles escalate — from 25.0:1–35.0:1 on pile 1 to 29.5:1–31.5:1 against 30 parts coffee plus cardboard (350:1) on pile 8. Misses report the resulting ratio as too green or too brown with which way to adjust; the last try on a pile warns `DANGER`. Three tries per pile, three lives per campaign, streak and spare-try bonuses, and hints that shave 15 points each off the pile's award. The calculator is paused mid-pile so a stale mix cannot answer it; `quit` returns to it. The view carries a `[Play] [Add] [+] [-] [Hint] [Undo] [Next] [Reset]` button row.

- `play` / `start` / `begin` — start the campaign; `next` / `again` restart after a win or loss (refused mid-pile).
- `add <parts>` — commit that many parts of the pile's add-material (1–99; a bare number works too). `+` / `-` (or `up`/`down`, `w`/`s`, …) adjust the pick, then `add` / `enter` / `go` commits it. Invalid adds spend no try.
- `hint` — up to 3 escalating hints per pile (direction, weighted start, equation), each −15 award points.
- `undo` — take back one game move while a campaign move can be undone; otherwise steps the calculator workspace as before.
- `score` — campaign status. `quit` / `stop` — leave the game, keeping the calculator and workspace.

## Calculator Commands

- `mix <material> <parts> ...` — volume-weighted C:N ratio (example: `mix grass 2 leaves 1`).
- `materials` — list all 8 greens/browns with published C:N ratios.
- `scale <total-parts>` — allocate a target batch total across the active mix materials with exact integer remainders.
- `balance` — estimate extra parts of dry leaves (`60:1`) or grass (`19:1`) toward the 30:1 target.
- `preset <1-4|name>` — load built-in domain preset (`balanced`, `kitchen`, `coffee`, `autumn`) or a saved preset.
- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage saved presets.
- `history [clear]` — inspect or clear the bounded mix history ring.
- `pin [a|b|clear]` / `compare` — pin two mixes and compare C:N deltas side by side.
- `undo` / `redo` — step backward or forward across active snapshots (game undo takes precedence mid-campaign).
- `export csv|md|json|graph` — export workspace state.
- `example`, `reset`, `help` — standard actions.

Snapshots are additive: legacy saves stay exactly `mix ...` (or the `ws1` workspace form), and a running or finished campaign appends one `game ...` record carrying score, lives, tries, pick, hints, streak, status, and the one-step undo state, so host saves restore calculator, workspace, and game together.

## Manifest, Build, and Test

- **App ID & Route:** `compost-ratio` (`version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/compost-ratio`, `wasm_bundle = "web/compost-ratio-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Tests & Build:** `roc test core/main.roc` (28 inline `expect` tests in `core/App.roc`, including clean-win, nine-miss loss, hint/undo/next, and snapshot/legacy round-trips), `bash program/build.sh`, `bash web/build.sh`, and `bash stdio/build.sh` (from `pkgs/id/apps/compost-ratio/`).
