# Compost Ratio Calculator

Estimates a pile's combined carbon-to-nitrogen (C:N) ratio by volume, lists typical published material ratios, balances piles toward 30:1, and proportionally scales mixes with `id-ratio-recipe` (`Batch.allocate_reduced`). Built on `id-utility-kit` for presets, undo/redo, bounded history, pinned A/B comparison, exports (`csv`, `md`, `json`, `graph`), and escape-free ASCII views (`<= 78` columns, no `0x1B` bytes).

## Commands

- `mix <material> <parts> ...` — volume-weighted C:N ratio (example: `mix grass 2 leaves 1`).
- `materials` — list all 8 greens/browns with published C:N ratios.
- `scale <total-parts>` — allocate a target batch total across the active mix materials with exact integer remainders.
- `balance` — estimate extra parts of dry leaves (`60:1`) or grass (`19:1`) toward the 30:1 target.
- `preset <1-4|name>` — load built-in domain preset (`balanced`, `kitchen`, `coffee`, `autumn`) or a saved preset.
- `preset save <name>`, `preset load <name>`, `preset del <name>`, `presets` — manage saved presets.
- `history [clear]` — inspect or clear the bounded mix history ring.
- `pin [a|b|clear]` / `compare` — pin two mixes and compare C:N deltas side by side.
- `undo` / `redo` — step backward or forward across active snapshots.
- `export csv|md|json|graph` — export workspace state.
- `example`, `reset`, `help` — standard actions.

## Manifest, Build, and Test

- **App ID & Route ([`app.toml`](app.toml)):** `compost-ratio` (`name = "Compost Ratio Calculator"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/compost-ratio"`, `wasm_bundle = "web/compost-ratio-web.wasm"`).
- **Supported Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`).
- **Purity & Wants (`app.toml:22-23`):** `purity = "pure"`, `permissions = []` (`core/App.roc:63-64` returns `wants = |_model| "{}"` per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Tests & Build:** Run from the repository root inside the pinned `pkgs/id` Nix shell (21 inline `expect` tests in `core/App.roc`):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/compost-ratio/core/App.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/compost-ratio/core/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/compost-ratio/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/compost-ratio/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/compost-ratio/stdio/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/compost-ratio/core/main.roc
nix develop ./pkgs/id --command python3 -I pkgs/id/scripts/roc_app_census.py --check --app compost-ratio
nix develop ./pkgs/id --command bash pkgs/id/apps/compost-ratio/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compost-ratio/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compost-ratio/stdio/build.sh
```

### Manifest (`app.toml`) Audit

Verified line-by-line against [`app.toml`](app.toml), [`core/App.roc`](core/App.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and the host build scripts (21 inline `expect` checks in `core/App.roc`):

| Field                                       | Declared Value                                                                                            | Verified Against Source                                                                                                                                                |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `"compost-ratio"` / `"Compost Ratio Calculator"` / `"0.1.0"`                                              | Matches `title` and `app_id` (`core/App.roc:42-43`)                                                                                                                    |
| `[app].primary_genre` / `genres`            | `"calculator"` / `["calculator", "everyday-tool"]`                                                        | Matches carbon-to-nitrogen mix calculator                                                                                                                              |
| `[program]`                                 | `kind = "roc-world"`, `source = "program/"`                                                               | [`program/main.roc`](program/main.roc) binds `App.program` (`core/App.roc:11-21`); [`program/build.sh`](program/build.sh) emits `compost-ratio.wasm`                   |
| `[interfaces.web]`                          | `mode = "adapter"`, `route = "/compost-ratio"`                                                            | [`web/main.roc`](web/main.roc) binds `App.program`                                                                                                                     |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | 8 line-mode hosts; [`stdio/main.roc`](stdio/main.roc) binds `App.stdio_program` (`core/App.roc:23-32`); [`stdio/build.sh`](stdio/build.sh) emits `compost-ratio-stdio` |
| `[platforms].default_surface` / `line_mode` | `"semantic"` / `true`                                                                                     | `Panel.keep_status` semantic output + escape-free `<= 78`-col `stdio_view`                                                                                             |
| `[platforms].wasm_bundle`                   | `"web/compost-ratio-web.wasm"`                                                                            | Built via [`web/build.sh`](web/build.sh) (`--output=compost-ratio-web.wasm`)                                                                                           |
| `[platforms].purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `wants =                                                                                                                                                               | _model | "{}"` (`core/App.roc:63-64`); conforms to [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world` capability protocol](../../examples/roc-world/ABI.md#capability-protocol) |

## Host ABI & Platform Contracts

- **World ([`program/main.roc`](program/main.roc))**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`, [`core/App.roc`](core/App.roc) `core/App.roc:11-21`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web ([`web/main.roc`](web/main.roc))**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`, `core/App.roc:11-21`) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio ([`stdio/main.roc`](stdio/main.roc))**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program`, `core/App.roc:23-32`) targeting the native `x64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capabilities (`core/App.roc:63-64`)**: returns `"{}"` (no host subscriptions or capability requests per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`).

## Schedule & CI Governance

- Fleet schedule registry: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md)
- Roc WebAssembly game/app workflow: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (scheduled daily at `17 7 * * *` UTC plus manual `workflow_dispatch`)
- Workspace CI check workflow: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (scheduled daily at `41 8 * * *` UTC plus manual `workflow_dispatch`)
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)
