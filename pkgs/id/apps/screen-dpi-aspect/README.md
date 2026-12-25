# Screen DPI and Aspect Ratio

Enter `screen 1920 1080 24 50` for a 24-inch display and a 50% resolution. This gives 91.8 PPI, a 16:9 aspect ratio, a 20.92 × 11.77 inch display, and an equivalent 960 × 540 resolution (45.9 PPI on the same panel). Use the visible panel diagonal, not the outside bezel.

Width and height are whole pixels from 1 to 16384; diagonal is 0.01 to 1000.00 inches; the optional scale defaults to 100 and accepts whole percentages from 1 to 400. Scaled dimensions round to the nearest pixel, with a minimum of one. Density and physical dimensions are rounded only at display precision using integer comparisons. Non-square pixels and bezel dimensions are not modeled.

Use `example` to fill the sample, `help` for commands or `reset` to clear. Saves store the last valid measurement, and invalid input retains it. The web, terminal and world adapters use the same pure state and never read or upload anything.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

Plain legacy snapshots (for example `screen 1920 1080 24.00 50`) remain accepted by `restore`, and non-default workspace state serializes cleanly with a `ws1` header (falling back to the initial state on malformed snapshots). Terminal output via `stdio_view` is escape-free ASCII wrapped to at most 78 columns.

## Platforms and build

Declared in `app.toml` (`id = "screen-dpi-aspect"`, `version = "0.1.0"`, `primary_genre = "dev-tool"`, `genres = ["dev-tool", "productivity"]`, `[program]` `kind = "roc-world"`, `source = "program/"`):

- **Supported platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Web interface**: `mode = "adapter"`, `route = "/screen-dpi-aspect"`, `wasm_bundle = "web/screen-dpi-aspect-web.wasm"`
- **Surface**: `default_surface = "semantic"`, `line_mode = true`
- **Capabilities & tests**: `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` and 23 inline `expect` checks in `core/App.roc`

Build and test commands:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
