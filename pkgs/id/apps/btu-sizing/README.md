# Room BTU & Heater Sizing

Estimate how much heat a room needs, in BTU per hour and watts, and the smallest common heater or mini-split size that covers it.

A 5 by 4 by 2.6 m room is 52 m³. With standard insulation and a 20 °C difference between inside and outside it needs 5,200 BTU/h (1,524 W), so a 6,000 BTU/h unit covers it. That is the `example` command; `reset` starts over.

## Manifest & Capabilities (`app.toml`)

- **App ID / Version:** `btu-sizing` (`0.1.0`)
- **Program:** `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `mode = "adapter"`, `route = "/btu-sizing"`
- **WASM bundle:** `web/btu-sizing-web.wasm`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface / input:** `default_surface = "semantic"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []`
- **Runtime `wants` (`core/App.roc`):** emits `{}`.

## Commands & Bounds

Inputs are single-line commands capped at `160` UTF-8 bytes (`Commands.read(raw, 160)`):

| Command               | What it does                                                                        |
| --------------------- | ----------------------------------------------------------------------------------- |
| `room 5 4 2.6`        | Sets length, width and height in metres, with up to two decimals.                   |
| `insulation standard` | Sets insulation to `good`, `standard` or `poor`.                                    |
| `delta 25`            | Sets the design temperature difference, 1 to 60 whole degrees C. The default is 20. |
| `windows 3.5`         | Sets the window area, 0 to 100 m² with up to two decimals.                          |
| `example`             | Loads the 5 × 4 × 2.6 m standard-insulation worked example.                         |
| `help` / `reset`      | Shows usage help or resets to initial defaults (`init(0)`).                         |

The estimate is a rule of thumb, not a heat-loss survey. At a 20 °C difference a room needs 80, 100 or 130 BTU/h per cubic metre for good, standard or poor insulation, and each square metre of window adds 120 BTU/h. Both scale in proportion to the difference, so a 30 °C difference needs one and a half times as much. Length and width run from 0.5 to 50 m and height from 1.5 to 10 m.

The equipment size is the smallest of 5,000, 6,000, 8,000, 10,000, 12,000, 14,000, 18,000, 24,000, 30,000 and 36,000 BTU/h that is at least the load. A load above 36,000 BTU/h needs more than one unit.

For cooling, set `delta` to the summer difference. The estimate leaves out sun, occupants and appliances, which add to a cooling load.

All figures are whole numbers of centimetres, hundredths of a square metre and BTU/h, rounded half up, so the same inputs give the same answer on every host. The app makes no network requests.

## Records, Snapshots & Verification

- **Manifest (`app.toml`):** `id = "btu-sizing"` (`name = "Room BTU & Heater Sizing"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/btu-sizing"`), 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/btu-sizing-web.wasm"`, `purity = "pure"`, `permissions = []` (`wants = |_model| "{}"` in `core/App.roc`).
- **`records`:** exported via `Panel.records(panel(model))`.
- **Snapshot (`btu <length> <width> <height> <insulation> <delta> <windows>`):** plain-text 7-field string using `-` for length/width/height when no room has been entered yet. `restore` replays the fields through `insulation`, `delta`, `windows`, and (if non-`-`) `room`, and requires canonical round-trip equality (`snapshot(s4) == text`), falling back to `init(0)` on malformed input.
- **Tests:** `core/App.roc` includes 30 `expect` tests covering sizing calculations, bounds, equipment step-up, and snapshot round-trips.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/btu-sizing/core/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/btu-sizing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/btu-sizing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/btu-sizing/stdio/build.sh
node pkgs/id/apps/btu-sizing/test-web.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) (`App.program`, defined at `core/App.roc:8-18` via `Panel.keep_status({ init, update, view, layout, records, wants, snapshot, restore })`) targeting the Wasm32 8-callback Plaza guest ABI v1 (`plaza_*`, `plaza_abi_version() -> 1`) specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) (`App.program`, `route = "/btu-sizing"`, `mode = "adapter"`, bundle `web/btu-sizing-web.wasm`) targeting the 8-callback Web Wasm ABI v1 (`web_*`) specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) (`App.stdio_program`, defined at `core/App.roc:20-29`) targeting the native `x64musl` and `arm64musl` 3-callback stdio host (`roc_init`, `roc_update`, `roc_view`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md) and [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Manifest & capability parity ([`app.toml`](app.toml) vs [`core/App.roc`](core/App.roc))**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`core/App.roc:63-64`) returns `"{}"` unconditionally (`wants = |_model| "{}"`) under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`c9c14a1c33ab`) on `2026-12-30T20:10:58Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "btu-sizing"`, `name = "Room BTU & Heater Sizing"`, `version = "0.1.0"`, `primary_genre = "calculator"`, `genres = ["calculator", "everyday-tool"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/btu-sizing"`, `wasm_bundle = "web/btu-sizing-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
  - [`core/App.roc`](core/App.roc) exports `program` (`core/App.roc:18`) and `stdio_program` (`core/App.roc:25`), implements `wants = |_model| "{}"` (`core/App.roc:63-64`), and contains `30` inline `expect` assertions (`core/App.roc:265-326`); zero code-level manifest drift observed.
