# Coffee Brew Ratio & Extraction Planner

[Open Coffee Brew Ratio](https://id-launchpad.developing-today.workers.dev/try/#coffee-brew-ratio) or enter `brew 30 15`. The worked example - 30 g coffee at 1:15 - needs 450 g water, split into a 60 g bloom (twice the coffee weight) plus three pours of 130 g (`Water: 450 g`, `Bloom: 60 g`, `Pours: 130 g + 130 g + 130 g`).

## Brew calculation

Enter `brew <coffee-grams> <ratio-denominator>` with coffee as a whole number from `1` to `9999` grams and the ratio denominator as a whole number from `1` to `30` (`15` means `1:15`). The same ratio math serves pour-over, French press and espresso starting points:

- Total water is `coffee * ratio`.
- Bloom is twice the coffee weight, capped at total water (`bloom = min(coffee * 2, water)`), so ratios below `1:3` produce `Pours: 0 g + 0 g + 0 g` (for example, `brew 1 1` gives `Water: 1 g`, `Bloom: 1 g`, `Pours: 0 g + 0 g + 0 g`).
- After the bloom, the remaining water splits evenly across three pours, with any remainder gram added to the third pour (for example, `brew 10 16` gives `46 g + 46 g + 48 g`).
- Prefer `1:10` to `1:17` for filter coffee and `1:1` to `1:3` for espresso, blooming only filter brews.

## Commands and limits

Single-line commands are capped at 160 UTF-8 bytes; multiline input is rejected.

- `brew <grams> <ratio>` — compute water, bloom, and three-pour split.
- `example` — run the worked example (`brew 30 15`).
- `help` — show brew usage and workspace commands.
- `reset` — clear the calculation and workspace state.

Invalid commands keep the last valid brew in `snapshot` while clearing the displayed result lines until a valid command or `help` is entered.

## Workspace commands

This utility integrates `id-utility-kit` (`util.Workspace`) for presets, history, A/B comparison, undo/redo, and safe exports:

- `preset save <name>` / `preset load <name>` / `preset del <name>` / `presets`
- `history` (newest-first) / `history clear`
- `pin a` / `pin b` / `compare`
- `undo` / `redo`
- `export csv` / `export md` / `export json` / `export graph`

## Snapshots and hosts

Plain legacy snapshots (for example `brew 30 15`) are emitted for a single default-workspace calculation and remain accepted by `restore`. Non-default workspace state serializes with a `ws1` header and is accepted up to 65,536 UTF-8 bytes; invalid or oversized snapshots fall back to a fresh session.

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "coffee-brew-ratio"`, `name = "Coffee Brew Ratio"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `topics = ["cooking"]`, `tags = ["coffee", "pour-over", "espresso", "kitchen-timer"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/coffee-brew-ratio"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/coffee-brew-ratio-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 24 inline `expect` tests)
- **Build & test:** `roc test apps/coffee-brew-ratio/core/main.roc` and `program/build.sh` (`program/coffee-brew-ratio.wasm`), `web/build.sh` (`web/coffee-brew-ratio-web.wasm`), `stdio/build.sh` (`stdio/coffee-brew-ratio-stdio`)

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), the [`roc-stdio` host README](../../examples/roc-stdio/README.md), and the [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) capability contract.
- **Adapter entrypoints & platform bindings:** `program/main.roc` (`line 10`, [`roc-world/platform.roc`](../../examples/roc-world/platform.roc)) and `web/main.roc` (`line 10`, [`roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)) expose `App.program` (wrapped via `Panel.keep_status` in `core/App.roc:21`); `stdio/main.roc` (`line 10`, [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)) exposes `App.stdio_program` (`core/App.roc:28-32`).
- **Program hooks & capability declarations:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `core/App.roc` hooks `wants = |_model| "{}"` (`lines 35-36`), `layout` (`lines 44-45`), `records` (`lines 57-58`), `snapshot` (`lines 209-210`), and `restore` (`lines 221-222`).
- **Build scripts & outputs:** `program/build.sh` (`program/coffee-brew-ratio.wasm`), `web/build.sh` (`web/coffee-brew-ratio-web.wasm`, checked via `wasm_size_budget coffee-brew-ratio coffee-brew-ratio-web.wasm`), and `stdio/build.sh` (`stdio/coffee-brew-ratio-stdio`) enforce a zero-argument interface and exit with status `2` on unexpected arguments.

## `app.toml` Manifest Drift Audit

- **Audit timestamp:** `2026-12-31T07:03:16Z` / `2026-12-31T01:03:16-06:00` (base commit `add19d45c13c16ecfbf74714e78abe1a17db550d`; model: `Gemini` generic runtime name)
- **Manifest fields verified (`tomllib.load`):** `id = "coffee-brew-ratio"`, `name = "Coffee Brew Ratio"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `topics = ["cooking"]`, `tags = ["coffee", "pour-over", "espresso", "kitchen-timer"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"`, `route = "/coffee-brew-ratio"`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/coffee-brew-ratio-web.wasm"`, `purity = "pure"`, `permissions = []`.
- **Source parity (`core/App.roc`, 331 lines; 24 inline `expect` checks at `L249-321`):** `title = "Coffee Brew Ratio"` and `app_id = "coffee-brew-ratio"` (`L83-84`), `wants = |_model| "{}"` (`L35-36`), `records` (`L57-58`), `web/build.sh` emits `coffee-brew-ratio-web.wasm`, and `program/main.roc`, `web/main.roc`, and `stdio/main.roc` match declared entrypoints. (Note: `app.toml` description mentions a "timed pour schedule" and tag `"kitchen-timer"`, while runtime purity is `"pure"` with `permissions = []` and static bloom/three-pour weight splits rather than live `time.tick` timers.)
- **Discrepancies:** None (0 code-level drift).
