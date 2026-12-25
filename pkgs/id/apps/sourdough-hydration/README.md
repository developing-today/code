# Sourdough & Baking Hydration Calculator

[Open Sourdough Hydration](https://id-launchpad.developing-today.workers.dev/try/#sourdough-hydration) or enter `dough 500 350 100 100 1000`. The filed worked example - 500 g flour, 350 g water and 100 g starter at 100% hydration - gives 75.0% total hydration, counting the starter in both the flour and water totals ((350 + 100) / (500 + 100)). Scaling that formula to a 1,000 g dough lists 526 g flour, 368 g water and 105 g starter (each rounded to the nearest gram; the rounded parts can sum a gram either side of the target).

Enter flour, water and starter in whole grams (flour 1-99999, water and starter 0-99999), the starter hydration as a whole percent (1-300), and the target total dough in grams (1-999999). Salt and other dry additions are not part of this calculator.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. In `app.toml` (`id = "sourdough-hydration"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/sourdough-hydration"`), the same pure Roc program (`purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` and 24 inline `expect` checks in `core/App.roc`) runs across all eight declared platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) on the `semantic` default surface (`line_mode = true`, `wasm_bundle = "web/sourdough-hydration-web.wasm"`).

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Build and test

From `pkgs/id/apps/sourdough-hydration` inside the pinned ID build environment on a Fleet runner:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
