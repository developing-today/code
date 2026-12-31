# Aquarium Stocking & Water-Change Calculator

Estimates replacement-water volume for nitrate reduction, source-water dilution, sequential partial water changes, and rule-of-thumb stocking density. Also includes **Tank Rescue**, a scored game mode built on the same dilution maths. Built on `id-utility-kit` for presets, undo/redo, bounded history, pinned A/B comparison, exports (`csv`, `md`, `json`, `graph`), and escape-free ASCII views (`<= 78` columns, no `0x1B` bytes).

The calculations assume complete mixing. They are calculation aids only, not veterinary advice or husbandry recommendations. Check source-water readings and consult an aquatic veterinarian or qualified aquarist for animal-care decisions.

## Tank Rescue (game)

GOAL: bring the tank's nitrate down to the target ppm before your moves or water budget run out. Each `pour <1-75>` changes that percent of the tank, moving nitrate toward the tap-water ppm. DANGER: waste raises nitrate after each non-winning pour at higher levels, so dithering loses. Finished levels are graded S-F (clean, hint-free wins grade highest; losses grade E/F).

- `play [easy|normal|hard]` — start a new run at level 1 (easy: 4 moves, +25% water; normal: 3 moves; hard: 2 moves, -15% water, double score). Non-zero seeds rotate tank/start/tap parameters per level (seed 0 is the legacy set). `reset` clears the run but keeps difficulty, seed and outstanding debt.
- `pour <1-75>` — change that percent of the tank (aliases `small`/`medium`/`large`, `pour10`/`pour25`/`pour50` canonicalise to `pour 10/25/50`; brackets and case canonicalise too, so `[POUR 50]` works). Live score: points per ppm removed, plus a win bonus for level, spare moves, and spare water; points pay outstanding debt first. Running out of moves/water above target loses the level.
- `hint` — costed and capped: first hint 25 debt, second 50, max 2 per level. `undo` — one per level, 15 debt, no refund of hint debt (otherwise the calculator undo). Debt survives undo, retry, `play` and `reset`, so it cannot be farmed away. `retry` — replay the level at its starting score (debt kept). `next` — after a win, escalate to a harder level; after a loss, retry the same level eased (+1 move, +20% water, max 3 eases).
- While a round is playing, the calculator/workspace verbs are locked (they would be an exact-pour oracle); refusals are loud `ERROR:` messages that consume no move, water, score or debt. They unlock when the round ends.
- Text/terminal views end with a state-aware `Buttons:` row whose labels are verbatim typed commands (only currently-valid, affordable commands are shown). Calculator records lines are unchanged by the game; a game run appends one reachable-state-validated `game2 ...` line to the snapshot (legacy `game1 ...` lines still restore), and calculator-only snapshots stay byte-identical to before.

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
- `example`, `reset`, `help` — standard actions (`wc`/`tap` alias `change`/`mix`; `start`/`game` alias `play`; `restart` aliases `retry`).

## Manifest, Build, and Test

Declared in [`app.toml`](app.toml):

- **App ID, Metadata & Route:** `id = "aquarium-stocking"`, `name = "Aquarium Stocking & Water-Change Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/aquarium-stocking"`, `wasm_bundle = "web/aquarium-stocking-web.wasm"`.
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Wants:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`; [`core/App.roc`](core/App.roc) `core/App.roc:126-127` returns `wants = |_model| "{}"`, conforming to [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Tests & Build:** Run from the repository root inside the pinned `pkgs/id` Nix shell (35 inline `expect` tests in `core/App.roc`, including Tank Rescue win/lose completion playthroughs via button-label commands; all three `build.sh` wrappers reject unexpected arguments with `exit 2` and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh)):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/aquarium-stocking/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/aquarium-stocking/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/aquarium-stocking/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/aquarium-stocking/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/aquarium-stocking/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/aquarium-stocking/core/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app aquarium-stocking
nix develop ./pkgs/id --command bash pkgs/id/apps/aquarium-stocking/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/aquarium-stocking/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/aquarium-stocking/stdio/build.sh
node pkgs/id/apps/aquarium-stocking/test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`App.program` via `Panel.keep_status` at `core/App.roc:18-28`) targeting the
  Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports + `memory`,
  `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`App.program`, bundle `web/aquarium-stocking-web.wasm`) targeting the Web
  Wasm ABI v1 (14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required +
  2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`App.stdio_program` at `core/App.roc:30-39`) targeting the native `x64musl`
  3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `core/App.roc:126-127` returns `"{}"` (no live
  subscriptions or capability requests), matching `purity = "pure"` and
  `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`) under
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)
  (35 inline `expect` checks in `core/App.roc`).

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md), runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`id roc game`, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`), and follows [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).

## Manifest Drift Audit

Verified line-by-line against [`app.toml`](app.toml) (`app.toml:1-23`) and Roc sources at commit `1108a4e57a6f`:

- **Identity & routing:** `id = "aquarium-stocking"`, `name = "Aquarium Stocking & Water-Change Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/aquarium-stocking"`, `wasm_bundle = "web/aquarium-stocking-web.wasm"`.
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
- **Purity, wants & tests:** `purity = "pure"`, `permissions = []` (`app.toml:22-23`) match `wants = |_model| "{}"` (`core/App.roc:126-127`) with zero host capability requests and `35` inline `expect` assertions (`core/App.roc:1406-1741`); `program/main.roc:10`, `web/main.roc:10`, and `stdio/main.roc:10` bind `App.program` / `App.stdio_program` (`core/App.roc:28`, `core/App.roc:35`) with zero code-level manifest drift.
