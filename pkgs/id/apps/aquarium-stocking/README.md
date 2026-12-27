# Aquarium Stocking & Water-Change Calculator

Estimates replacement-water volume for nitrate reduction, source-water dilution, sequential partial water changes, and rule-of-thumb stocking density. Also includes **Tank Rescue**, a scored game mode built on the same dilution maths. Built on `id-utility-kit` for presets, undo/redo, bounded history, pinned A/B comparison, exports (`csv`, `md`, `json`, `graph`), and escape-free ASCII views (`<= 78` columns, no `0x1B` bytes).

The calculations assume complete mixing. They are calculation aids only, not veterinary advice or husbandry recommendations. Check source-water readings and consult an aquatic veterinarian or qualified aquarist for animal-care decisions.

## Tank Rescue (game)

Goal: bring the tank's nitrate down to the target ppm before your moves or water budget run out. Each `pour <1-75>` changes that percent of the tank, moving nitrate toward the tap-water ppm — so judging the exact percent matters, and overshooting wastes water bonus.

- `play [easy|normal|hard]` — start a new run at level 1 (easy: 4 moves, +25% water; normal: 3 moves; hard: 2 moves, -15% water, double score). `reset` clears the run but keeps the chosen difficulty.
- `pour <1-75>` — change that percent of the tank (aliases `small`/`medium`/`large`, `pour10`/`pour25`/`pour50` canonicalise to `pour 10/25/50`). Live score: points per ppm removed, plus a win bonus for level, spare moves, and spare water. Running out of moves/water above target loses the level.
- `hint` — free: the exact winning pour, or why it cannot fit the remaining water/moves.
- `undo` — refund the last pour (otherwise the calculator undo). `retry` — replay the level at its starting score. `next` — advance after a win; levels escalate (bigger tank, higher start ppm, dirtier tap water, tighter water budget).
- Text/terminal views end with the button row `[play] [pour 10] [pour 25] [pour 50] [hint] [undo] [next] [reset]` (<= 78 cols). Calculator records lines are unchanged by the game; a game run appends one validated `game1 ...` line to the snapshot, and calculator-only snapshots stay byte-identical to before.

## Commands

- `change <tank-L> <current-ppm> <target-ppm>` — single water change assuming 0 ppm replacement water (example: `change 75 40 20`).
- `mix <tank-L> <current-ppm> <target-ppm> <source-ppm>` — water change accounting for non-zero source-water nitrate.
- `series <tank-L> <current-ppm> <pct> <steps>` — nitrate remaining after N sequential partial changes.
- `stock <tank-L> <fish-cm>` — rule-of-thumb L/cm bioload band.
- `preset <1-4|name>` — load built-in domain preset (`nano`, `community`, `planted`, `cichlid`) or a saved preset.
- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage saved presets.
- `history [clear]` — inspect or clear the bounded calculation history ring.
- `pin [a|b|clear]` / `compare` — pin two calculations and compare volume deltas side by side.
- `undo` / `redo` — step backward or forward across active snapshots.
- `export csv|md|json|graph` — export workspace state.
- `example`, `reset`, `help` — standard actions (`wc`/`tap` alias `change`/`mix`; `start`/`game` alias `play`; `restart` aliases `retry`).

## Manifest, Build, and Test

- **App ID & Route:** `aquarium-stocking` (`version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/aquarium-stocking`, `wasm_bundle = "web/aquarium-stocking-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Tests & Build:** `roc test core/main.roc` (28 inline `expect` tests in `core/App.roc`, including a Tank Rescue completion playthrough) and `bash web/build.sh` (from `pkgs/id/apps/aquarium-stocking/`).
