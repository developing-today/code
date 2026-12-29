# JOTEGO `JTFRAME` `jtsim` Scene Verification & Auto-Generated Catalog Patterns for ROC Arcade

- **Slug**: `jotego-jtframe-jtsim-scene-verification-and-mra-catalog-patterns-for-roc-arcade`
- **Lane**: `games-and-engines` (Lane 1)
- **Batch**: `lane1-b052`
- **Status**: `r2` (promoted deep research)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Parent Deep-Dive**: [JOTEGO `jtcores`/`JTFRAME`, SuperStation One & Analogue Pocket `openFPGA` (2026)](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)
- **Related Articles**:
  - [MAME Lua Plugin & CHD Catalog Patterns for ROC Arcade](./mame-lua-plugin-and-chd-catalog-patterns-for-roc-arcade.md)
  - [exA-Arcadia 4-Slot Cartridge & JVS Cabinet Lessons for ROC Arcade](./exa-arcadia-4-slot-cartridge-and-jvs-cabinet-lessons-for-roc-arcade.md)
- **Primary Citations**:
  - [JOTEGO `jtcores` Repository (`JTFRAME`, `jtsim`, `jtbin`)](https://github.com/jotego/jtcores)
  - [JOTEGO `JTFRAME` Macro & Simulation Documentation (`macros.md`)](https://github.com/seanpm2001/Jotego_JTCores/blob/master/modules/jtframe/doc/macros.md)
  - [ROC Arcade Program Requirements Ledger (`doc/roc-arcade-program/REQUIREMENTS.md`)](../../../roc-arcade-program/REQUIREMENTS.md)

## 1. Executive Summary & Transfer Goal

Maintaining **382 ROC Arcade games and utilities** across `pkgs/id/apps/*/app.toml`, `pkgs/roc/applications/`, and Launchpad/Super (`doc/roc-arcade-program/REQUIREMENTS.md`, `R1`–`R17`) creates the exact same scaling hazards that **JOTEGO `jtcores`/`JTFRAME`** solved across **1,250+ FPGA arcade titles** ([jotego/jtcores](https://github.com/jotego/jtcores)): catalog drift between manifests and published lists, silent visual/audio/logic regressions across dozens of targets, and inconsistent cabinet/operator controls.

This article translates three concrete `JTFRAME` engineering patterns—**source-generated catalogs (`jtbin/game_list`)**, **deterministic scene verification (`jtsim -s <scene>`)**, and **uniform cabinet operator controls**—into an actionable architecture for the ROC Arcade Catalog (`#28437`) without importing FPGA/MRA ROM-loading complexity that does not apply to pure-Roc games.

## 2. Architecture & Pattern Translation (`JTFRAME` → ROC Arcade)

### 2.1 Source-Generated Catalog Index (`jtbin/game_list` → `app.toml` + `catalog.py`)

In `jtcores`, `jtbin/game_list` is never hand-edited; it is generated directly from core source definitions and MRA metadata on every release so documentation and release artifacts cannot diverge ([jotego/jtcores](https://github.com/jotego/jtcores)).

In `developing-today/code`, `REQUIREMENTS.md` (`R1`, `R4`, `R11`, `R12`, `R15`) already establishes `app.toml`, `app-metadata.json`, `packaged.json`, `roc_app_census.py`, `app_roster.py --check`, `catalog.py --check`, and `pkgs/id-explorer/super/cabinet-registry.json`. Applying the `JTFRAME` single-source invariant means:

- **Single Canonical Per-Cartridge Manifest (`app.toml`)**: Treat `app.toml` as the sole human-edited metadata source (slug, title, genre, version, player count, target adapters `web`/`stdio`/`program`, logical resolution, control sheet, capability grants `graph`/`graph.read`, and content SHA-256).
- **Deterministic Build-Time Generation**: Derive `CENSUS.json`, `CENSUS.md`, `app-metadata.json`, `packaged.json`, and Launchpad store cards strictly via `roc_app_census.py` / `catalog.py`—failing CI if any generated index differs from `app.toml` or if a `cabinet-registry.json` index shifts (`R12` immutability).
- **Clean IP / Asset Separation**: Mirror `JTFRAME`'s strict split between open-source core logic (`jtcores`) and distributed release bundles (`JTBIN`) by keeping proprietary/large media assets out of core Roc source trees and referencing them by content hash.

### 2.2 Named Scene Verification (`jtsim -s <scene>` → `ver/<scene>` Golden Fixtures)

In `JTFRAME`, hardware engineers capture small deterministic machine-state scenes under `cores/<name>/ver/<scene>` and invoke `jtsim -s <scene>` (which sets simulation macros including `SIMULATION` and `-scene` flags, [JTFRAME `macros.md`](https://github.com/seanpm2001/Jotego_JTCores/blob/master/modules/jtframe/doc/macros.md)) to step frames deterministically and detect graphics, timing, or audio regressions before committing RTL changes.

Because ROC Arcade games are pure-function Roc state machines (`init`, `step`, `render`, `id-replay-overlay` per `R3`/`R9`), they are **even better suited** to `ver/<scene>` verification than Verilog RTL:

- **Scene Fixture Layout (`pkgs/id/apps/<slug>/ver/<scene>.json.zst` or `.ron`)**:
  - `seed`: Deterministic PRNG seed (`u64`).
  - `initial_state`: Optional serialized mid-game snapshot (e.g., boss fight, escrow trade, collision corner case) so CI tests deep gameplay without replaying 10,000 intro frames.
  - `inputs`: Compact tick-indexed input trace (`[(tick, input_bitmask)]`), directly compatible with `R9`'s `id-replay-overlay` format.
  - `checkpoints`: Expected BLAKE3/SHA-256 state hash + key invariants (score, HP, entity count, audio event IDs, terminal win/loss state) at selected ticks (`t=60`, `t=300`, `t=end`).
- **Storage & CI Runtime Budget**: A JSON/compact-binary state+input fixture for a pure-Roc arcade game is typically **1–8 KiB uncompressed (<2 KiB zstd)**—well under the 64 KiB budget—and executes hundreds of deterministic ticks in **<15 ms per scene** under `roc test` or native host runners, enabling 298+ cartridges to run golden-scene regression suites in **under 5 seconds** in parallel CI.

### 2.3 Uniform Cabinet Operator Controls & Adapter Parity

`JTFRAME` standardizes cabinet operator keys across every single arcade core (`F2` Service, `F3` Reset, `T` Tilt, `P` Pause, Coin/Start/Button mappings) regardless of whether the target is MiSTer FPGA or Analogue Pocket ([Parent Deep-Dive](./jotego-jtcores-jtframe-superstation-one-and-analogue-pocket-openfpga-arcade-2026.md)).

ROC Arcade spans three host adapters (`web/`, `stdio/`, `program/` per `R4`) plus Super's 3D Arcade Room (`R11`–`R14`). Standardizing an operator control contract in `id-utility-kit` / `id-replay-overlay` guarantees:

| Operator Action            | `JTFRAME` Convention  | Proposed ROC Arcade Standard (`web/` + `stdio/` + Super)                                                      |
| :------------------------- | :-------------------- | :------------------------------------------------------------------------------------------------------------ |
| **Service / Config Menu**  | `F2`                  | `F2` (or `Shift+S` in `stdio/`) — opens deterministic settings, difficulty/preset selector, and control sheet |
| **Hard Reset**             | `F3`                  | `F3` — resets simulation to `init(seed)` and logs an attempt boundary in `id-roguelike` / `id-replay-overlay` |
| **Pause / Step**           | `P`                   | `P` (pause/resume) + `.` (single-tick step when paused for debugging & replay inspection)                     |
| **Replay / Ghost Overlay** | N/A (`jtsim` offline) | `R` — toggles `R9` multi-replay overlay / scrub bar                                                           |
| **Exit to Arcade Room**    | OSD Menu              | `Esc` (double-tap or hold) — returns cleanly to Super cabinet walk-in without losing attempt history          |

## 3. Trade-Offs & Failure Modes

1. **Brittle Full-Frame Pixel Hashes vs. Semantic State Hashes**: Hashing raw WebGL/Canvas RGBA buffers across headless Chrome, macOS, and Linux breaks on font-hinting and GPU antialiasing differences. **Mitigation**: Hash the **pure Roc simulation state + logical draw-command list** in `ver/<scene>` CI tests, and keep `capture-app-screenshots.mjs` (`R15`) strictly for non-blank visual sanity checks rather than bit-exact pixel equality.
2. **Schema Churn Breaking `initial_state` Snapshots**: When a game's internal Roc state record adds a field, serialized `initial_state` fixtures fail to deserialize. **Mitigation**: Prefer **seed + input-trace** fixtures (starting from `init(seed)`) for long-lived golden scenes, reserving mid-game `initial_state` snapshots only for deep-state bugs with explicit `schema_version` tags.
3. **DIP-Switch / Preset Explosion**: Unlike arcade PCBs with physical DIP switches (note `JTFRAME` `macros.md` warns DIPs are not hardcoded in MRA strings), Roc games use typed presets (`R5`). **Mitigation**: Express presets as typed enums in `app.toml` so `ver/<scene>` can reference a named preset cleanly.
4. **Adapter Drift (`web/` vs. `stdio/`)**: Fixing a bug in `web/` JS glue without updating `stdio/` or `game/` breaks `R4` parity. **Mitigation**: Run `ver/<scene>` directly against the pure `game/` module in `roc test` so logic cannot depend on DOM/Canvas side effects.

## 4. Cross-Platform, WebAssembly & Android Implications

- **WebAssembly (`web/` & Super Arcade Room)**: Because `ver/<scene>` runs against pure Roc state transitions, the exact same input trace that passes in native CI reproduces frame-for-frame inside the browser Wasm runtime and powers `R9`'s simultaneous multi-replay ghost overlay.
- **Android / Mobile Touch Controls**: A uniform per-cartridge control sheet declared in `app.toml` (d-pad + action button count + operator actions) allows Launchpad's mobile web/Android shell to auto-generate consistent virtual gamepad overlays without per-game UI boilerplate.
- **Headless / Terminal (`stdio/`)**: Uniform operator bindings (`F2`/`F3`/`P`) plus text-mode `ver/<scene>` replay let developers debug any of the 298 games over SSH or CI logs without launching headless Chrome.

## 5. Evidence Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts (Primary Docs & Repo Inspection)**:
  - `jotego/jtcores` uses `JTFRAME` to abstract multi-target FPGA hardware, auto-generates `jtbin/game_list` from source (1,250+ titles as of Sept 2026), runs `jtsim -s <scene>` against `cores/<name>/ver/<scene>` with `SIMULATION`/`-scene` flags, and standardizes `F2`/`F3`/`P` cabinet controls ([jotego/jtcores](https://github.com/jotego/jtcores), [JTFRAME `macros.md`](https://github.com/seanpm2001/Jotego_JTCores/blob/master/modules/jtframe/doc/macros.md)).
  - `doc/roc-arcade-program/REQUIREMENTS.md` (`R1`–`R17`) specifies `roc_app_census.py`, `app.toml`, `app-metadata.json`, `packaged.json`, `cabinet-registry.json` immutability, `id-replay-overlay`, and 285+ `pkgs/id/apps/` across `web/`, `stdio/`, and `program/`.
- **Vendor / Maintainer Claims**:
  - `JTFRAME` documentation notes broader FPGA platform support than the subset published in `JTBIN`; actual parity varies per core.
- **Speculation / Open Engineering Hypotheses**:
  - Running 382 `ver/<scene>` fixtures in under 5 seconds in CI assumes parallel `roc test` / compiled test-harness execution and compact (<8 KiB) input traces; exact wall-clock timing must be measured on Fleet CI runners once the first 24 Arcade Room titles (`R11`) adopt `ver/<scene>`.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Store player-recorded replay traces (`ver/<scene>`-compatible format) and roguelike attempt ledgers (`R8`) as content-addressed `id` graph records (`R6`) so ghost replays sync cleanly across devices.
- **Roc**: Embed `ver/<scene>` golden-scene tests directly into the 6 Wave 2 shared pure-Roc packages (`id-rpg-core`, `id-roguelike`, `id-replay-overlay`, and `id-social`, which import `id-foundation` via `package.roc`, plus zero-dependency `id-economy` and `id-utility-kit`, `R3`) and all featured ROC Arcade cartridges (`R10`).
- **Launchpad**: Generate Launchpad store cards, control-sheet badges, and verified-scene status indicators automatically from `app.toml` via `catalog.py --check` (`R15`), eliminating hand-maintained catalog drift.
- **Super**: Enforce uniform `F2`/`F3`/`P`/`R`/`Esc` operator controls across all 24 front Arcade Room cabinets and Warehouse cabinets (`R11`–`R14`) without breaking `cabinet-registry.json` immutability (`R12`).
- **Fleet**: Run `ver/<scene>` golden-scene checks + `roc_app_census.py --check` as a fast PR merge gate on Fleet CI runners, reserving heavier headless Chrome screenshot captures (`capture-app-screenshots.mjs`) for release/nightly builds.
