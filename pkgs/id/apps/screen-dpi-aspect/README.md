# Screen DPI and Aspect Ratio

Enter `screen 1920 1080 24 50` for a 24-inch display and a 50% resolution. This gives 91.8 PPI, a 16:9 aspect ratio, a 20.92 × 11.77 inch display, and an equivalent 960 × 540 resolution (45.9 PPI on the same panel). Use the visible panel diagonal, not the outside bezel.

Width and height are whole pixels from 1 to 16384; diagonal is 0.01 to 1000.00 inches; the optional scale defaults to 100 and accepts whole percentages from 1 to 400. Scaled dimensions round to the nearest pixel, with a minimum of one. Density and physical dimensions are rounded only at display precision using integer comparisons. Non-square pixels and bezel dimensions are not modeled.

Use `example` to fill the sample, `help` for commands or `reset` to clear. Saves store the last valid measurement, and invalid input retains it. The web, terminal and world adapters use the same pure state and never read or upload anything.

## Manifest & Adapters (`app.toml`)

- **App ID / Version**: `screen-dpi-aspect` (`0.1.0`)
- **Web Interface**: `mode = "adapter"`, `route = "/screen-dpi-aspect"`, `wasm_bundle = "web/screen-dpi-aspect-web.wasm"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "semantic"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`

The `program/`, `web/`, and `stdio/` adapters wrap `core/App.roc` (`core/main.roc`). From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/screen-dpi-aspect/core/main.roc
bash apps/screen-dpi-aspect/program/build.sh
bash apps/screen-dpi-aspect/web/build.sh
bash apps/screen-dpi-aspect/stdio/build.sh
```
