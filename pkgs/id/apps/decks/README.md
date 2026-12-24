# Decks (Markdown Slide Viewer)

Pure multi-platform Markdown slide deck viewer built on `Ui`, `Line`, and
`RocJson`. Compiles to `roc-world` (`program/decks.wasm`), `roc-web-wasm`
(`web/decks-web.wasm`), and `roc-stdio` (`stdio/decks-stdio`), and declares
all 8 supported platforms in `app.toml` (`roc-world`, `roc-web-wasm`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh`; route `/decks`, `default_surface = "semantic"`, `line_mode = true`,
`purity = "pure"`, `permissions = []`) with zero WASM host imports and zero
`0x1B` escape bytes on stdio.

## Features

- Built-in 4-slide Markdown deck split on `---` delimiters with `# Title`,
  slide body items, and speaker notes (`Note: ...`).
- Safe total index clamping (`goto -5` -> `0`, `goto 999` -> `total_slides - 1`)
  that never renders out-of-range errors.
- Toggleable speaker notes (`notes`) and overview/outline grid mode
  (`overview` / `outline`).
- Dynamic Markdown deck loading (`load <md>`).

## Commands

- `next` / `prev` — advance or step back one slide (clamped safely)
- `goto <int>` — jump to a 0-based slide index (negative/overflow safely clamped)
- `notes` / `notes on` / `notes off` — toggle or set speaker notes visibility
- `overview` / `outline` — toggle overview grid mode listing all slides
- `load <md>` — load a new Markdown deck separated by `---` lines (supports `\n`)
- `status` / `quit` — inspect state or exit session

## Platforms and build

Declared in `app.toml` (`id = "decks"`, `version = "0.1.0"`, `primary_genre = "productivity"`, `genres = ["productivity", "dev-tool"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/decks"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/decks-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` defines `wants = |_model| "{}"`)
- **Tests:** 7 inline `expect` tests in `core/App.roc` (`roc test core/main.roc`)

From this app's directory inside the `pkgs/id` Nix development shell:

```sh
roc test core/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
```
