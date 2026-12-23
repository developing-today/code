# Sticky Did-It

Multi-platform Roc sticky notes + Did-It habit/expectation tracker (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).

## Features

- Sticky note revision DAG preserving concurrent heads (no silent LWW overwrite).
- Recurring expectations with completion records, streaks, and viewer-scoped WriterSet trust oracle.
- Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.

## Platforms and Build

Declared in `app.toml`:

- **Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "semantic"`, `line_mode = true`
- **Web Interface:** `route = "/sticky-didit"`, `wasm_bundle = "web/sticky-didit-web.wasm"`
- **Purity & Permissions:** `purity = "impure"`, `permissions = ["document.put"]` (note: `core/App.roc` currently emits `wants = |_model| "{"v":1,"subscribe":["notes"],"requests":[]}"`, subscribing to `"notes"` with empty `requests`)

Build and check from `pkgs/id/apps/sticky-didit/`:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
