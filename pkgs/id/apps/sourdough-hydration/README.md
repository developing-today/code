# Sourdough & Baking Hydration Calculator

[Open Sourdough Hydration](https://id-launchpad.developing-today.workers.dev/try/#sourdough-hydration) or enter `dough 500 350 100 100 1000`. The filed worked example - 500 g flour, 350 g water and 100 g starter at 100% hydration - gives 75.0% total hydration, counting the starter in both the flour and water totals ((350 + 100) / (500 + 100)). Scaling that formula to a 1,000 g dough lists 526 g flour, 368 g water and 105 g starter (each rounded to the nearest gram; the rounded parts can sum a gram either side of the target).

Enter flour, water and starter in whole grams (flour 1-99999, water and starter 0-99999), the starter hydration as a whole percent (1-300), and the target total dough in grams (1-999999). Salt and other dry additions are not part of this calculator.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

Workspace commands (powered by `id-utility-kit`): `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets`, `history`, `history clear`, `pin a`, `pin b`, `compare`, `undo`, `redo`, and `export csv|md|json|graph`.

## Manifest & Adapters (`app.toml`)

- **App ID / Version**: `sourdough-hydration` (`0.1.0`)
- **Web Interface**: `mode = "adapter"`, `route = "/sourdough-hydration"`, `wasm_bundle = "web/sourdough-hydration-web.wasm"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

The `program/`, `web/`, and `stdio/` adapters wrap `core/App.roc` (`core/main.roc`). From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/sourdough-hydration/core/main.roc
bash apps/sourdough-hydration/program/build.sh
bash apps/sourdough-hydration/web/build.sh
bash apps/sourdough-hydration/stdio/build.sh
```
