# Compost Ratio Calculator

Enter `mix` followed by material and volume-parts pairs to estimate a pile's combined carbon-to-nitrogen ratio. For example, `mix grass 2 leaves 1` mixes two parts of grass clippings (about 19:1) with one part of dry leaves (about 60:1) and reports a combined ratio of 32.7:1 — inside the ideal 25:1 to 35:1 band for hot composting, near the classic 30:1 target.

Materials and their typical published ratios: grass 19:1, leaves 60:1, straw 80:1, coffee 20:1, scraps 15:1, manure 15:1, wood 400:1, and cardboard 350:1. Parts are whole numbers from 1 to 100 per material. The combined ratio is the volume-weighted mean rounded to tenths (`< 25.0:1` reports `"Too green"`, `25.0:1` to `35.0:1` reports `"In the ideal 25:1 to 35:1 band"`, and `> 35.0:1` reports `"Too brown"`); the app also reports total volume in parts and moisture guidance. Invalid entries leave the previous estimate intact.

## Commands and Input Limits

Inputs are read as a single line capped at 300 UTF-8 bytes via `Commands.read(raw, 300)` (multiline or oversized inputs return guidance without altering the previous estimate):

- `mix <material> <parts>...` — requires at least one pair, an even token count after `mix`, recognized material names, and whole integer parts in `1..=100`.
- `example` — loads `mix grass 2 leaves 1`.
- `help` — displays command usage guidance.
- `reset` — resets to `init(0)`.

## Records, Wants, and Snapshots

- **`wants`**: Returns `"{}"` (pure; no host clock or capability requests).
- **`records` & views**: `records` emits `Panel.records(panel(model))`, `layout` uses `Panel.with_help(panel(model), "Try an example")`, and `stdio_program` renders `Panel.text(panel(model))`.
- **`snapshot` / `restore`**: Serializes `model.words` joined by spaces (`Str.join_with(model.words, " ")`). `restore` replays `update(init(0), 1, text)` only when `text` starts with `"mix "`; otherwise it falls back to `init(0)`.

## Platforms, Build, and Checks

Declared in `app.toml`:

- **App ID / Route**: `compost-ratio` (`name = "Compost Ratio Calculator"`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/compost-ratio`, `wasm_bundle = "web/compost-ratio-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

Run these commands in the pinned ID build environment on a Fleet runner, starting in this app's directory:

```sh
roc test core/main.roc    # 9 inline expect tests in core/App.roc
bash program/build.sh     # outputs program/compost-ratio.wasm
bash web/build.sh         # outputs web/compost-ratio-web.wasm
bash stdio/build.sh       # outputs stdio/compost-ratio-stdio (--target=x64musl)
```

Both `program/build.sh` and `web/build.sh` compile with `--target=wasm32 --wasm-memory=8454144` followed by `wasm-opt -Os --all-features`, `wasm-tools strip`, and `wasm-tools validate`.
