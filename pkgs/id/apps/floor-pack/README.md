# Floor Pack

[Open Floor Pack](https://id-launchpad.developing-today.workers.dev/try/#floor-pack) or enter `floor 15 12 20 36.50 10`. A 15 by 12 foot room has 180 square feet of floor. Add 10% for cuts to get 198 square feet. Ten boxes at 20 square feet each cost $365 before tax and provide 20 square feet beyond the room area, including the cut allowance.

Enter length and width in decimal feet (0.01–999.99), square feet per box (0.01–9999.99), dollars per box (0–9999.99), and a whole percentage for cuts (0–100). Use 12.5 feet for 12 feet 6 inches. The calculator applies the percentage before rounding up to whole boxes. Labor, underlayment and trim are separate.

Use `example` for the sample or `reset` to clear it. Saved inputs restore the last valid calculation. The same local Roc program runs in the browser, world and line hosts.

## Workspace commands

- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage named presets.
- `history`, `history clear` — list recent calculations (newest first) or clear history.
- `pin a`, `pin b`, `compare` — pin calculations to A/B slots and compare them side by side.
- `undo`, `redo` — step backward and forward through committed calculations.
- `export csv`, `export md`, `export json`, `export graph` — export workspace state.

## Platforms and manifest

Declared in `app.toml` (`id = "floor-pack"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter route `/floor-pack`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, `wasm_bundle = "web/floor-pack-web.wasm"`), `roc-stdio` (`stdio/main.roc`), `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface, execution & tests:** `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (`core/App.roc` implements `wants = |_model| "{}"` and defines 27 inline `expect` checks)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/floor-pack/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/floor-pack/stdio/build.sh
```
