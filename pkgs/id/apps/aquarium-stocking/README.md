# Aquarium Stocking & Water-Change Calculator

Estimates replacement-water volume for nitrate reduction, source-water dilution, sequential partial water changes, and rule-of-thumb stocking density. Built on `id-utility-kit` for presets, undo/redo, bounded history, pinned A/B comparison, exports (`csv`, `md`, `json`, `graph`), and escape-free ASCII views (`<= 78` columns, no `0x1B` bytes).

The calculations assume complete mixing. They are calculation aids only, not veterinary advice or husbandry recommendations. Check source-water readings and consult an aquatic veterinarian or qualified aquarist for animal-care decisions.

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
- `example`, `reset`, `help` — standard actions.

## Manifest, Build, and Test

- **App ID & Route:** `aquarium-stocking` (`version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/aquarium-stocking`, `wasm_bundle = "web/aquarium-stocking-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Wants:** `purity = "pure"`, `permissions = []` (`core/App.roc` returns `wants = |_model| "{}"`).
- **Tests & Build:** `roc test core/main.roc` (19 inline `expect` tests in `core/App.roc`) and `bash web/build.sh` (from `pkgs/id/apps/aquarium-stocking/`).
