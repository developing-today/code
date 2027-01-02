# Hex Tactics

A deterministic, pure integer radius-3 axial hex skirmish built on `HexRules.roc`. Play hotseat as Side A and Side B, or toggle the deterministic tactical AI bot for Side B across 3 escalating stages.

## Rules

- Board: axial hexagon of radius 3 (`q, r, s = -q-r` in `-3..3`, 37 cells).
- Escalating stages (`stage 1|2|3`, or automatic advance on `next`):
  - **Stage 1 — Twin Pass**: `(0,0)` is the **shrine**; `(1,-1)` and `(-1,1)` alternate **hill** and **forest** by `seed % 2` (10 HP per side).
  - **Stage 2 — Highland Ridge**: diagonal hill ridge with flanking forest cover; veteran Side B infantry (+1 HP).
  - **Stage 3 — Citadel Grove**: contested forest ring around the shrine and twin sniper hills; elite Side B vanguard (+1 HP infantry & rider).
- Squads (base): `infantry` (4 HP, move 1, range 1, power 2), `archer` (3 HP, move 1, range 2, power 1), `rider` (3 HP, move 2, range 1, power 2).
- Terrain & tactics: **hill** grants `+1` attack range; **forest** reduces incoming damage by `1` (minimum `1`); **flanking** grants `+1` bonus damage when another living ally is adjacent to the target.
- Victory: eliminate the opposing squad **or** hold the central shrine for 3 consecutive rounds. At round 24, higher remaining HP wins (tie is a draw).

## Commands

- `move q1,r1 q2,r2` — move one of your units to a legal empty hex.
- `attack q1,r1 q2,r2` — attack an enemy unit in range (adds `+1` flanking bonus when supported).
- `preview q,r` (or `select q,r`, `clear`) — highlight legal move & attack hexes in text view and `records.scene` beams.
- `stage 1|2|3` — choose stage before your first move.
- `end` (or `pass`, `e`) — end the current side's turn.
- `bot` (or `solo`) — toggle the deterministic tactical AI bot for Side B (evaluates lethal kills, flanking setups, archer hill preference & melee spacing, shrine urgency, and threat damage).
- `hint` — recommend the highest-value action across all un-acted units for the side to act, without playing it.
- `auto` — let the bot play the current side's whole turn.
- `pause` (or `p`) — freeze gameplay (`wants()` remains `"{}"`).
- `help` (or `h`, `?`) — toggle the tactical help & unit/terrain legend overlay.
- `Esc` (`esc`, `escape`) — close Help if open, else toggle Pause (never stored as raw ESC bytes).
- `next` (or `n`) — after the match, advance to the next seed (wrapping safely) and next stage (`1 -> 2 -> 3 -> 1`), keeping bot setting.
- `reset` (or `restart`, `r`) — start a fresh match on the current seed and stage.

The view shows the stage, goal, live score (10 per HP, 25 per living unit, 15 per shrine round), flanks landed, move/attack preview, danger warnings (shrine about to fall, round cap near, a unit at 1 HP), pause/help overlays, and declared buttons `[End] [Hint] [Auto] [Bot] [Pause] [Help] [Next] [Reset]`.

Saves use `HistorySave` (`id-midway-kit`) and `records` emits `match` `app_result`, `RunGraph` proposals, `id.backup/v2` manifests (`id-graph`), adaptive `tactics` theme `mml`/`music`, JSON-escaped `audio_cues`, and a declarative `15x15` `scene` (`layers`, `beams`, `entities`, `hud`) compatible with `scene-canvas.mjs` and `audio-bridge.mjs`.

## Hosts and checks

Declared in `app.toml` (`id = "hex-tactics"`, `name = "Hex Tactics"`, `version = "0.1.0"`, `primary_genre = "tactics"`, `genres = ["tactics", "strategy"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/hex-tactics"`): supports all eight platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), using `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/hex-tactics-web.wasm"`, `purity = "pure"`, and `permissions = []`. In `game/Game.roc`, `wants = |_m| "{}"` (no runtime capability subscriptions or requests).

From the repository root (`game/Game.roc` carries 19 inline `expect` tests and `game/HexRules.roc` carries 29 inline `expect` tests — 48 total):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hex-tactics/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-tactics/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-tactics/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-tactics/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/hex-tactics/test-web.mjs
nix develop ./pkgs/id --command node pkgs/id/apps/hex-tactics/test-hosts.mjs
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio_full(Game.program, "hex-tactics")`) targeting the native `x64musl`/`arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: [`game/Game.roc`](game/Game.roc) lines 144–145
  return `wants = |_m| "{}"` (exercised by inline `wants` `expect` checks at
  `game/Game.roc:1339-1340`; zero runtime host subscriptions or capability
  requests per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
  [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching [`app.toml`](app.toml) lines 22–23 (`purity = "pure"`, `permissions = []`;
  `Game.program` at `game/Game.roc:49-59`, 19 inline `expect` checks in `game/Game.roc`
  plus 29 in `game/HexRules.roc`, 48 total).

## Manifest Drift & Census Verification

- **Manifest & source alignment:** Audited line-by-line against [`app.toml`](app.toml) (`id = "hex-tactics"`, `name = "Hex Tactics"`, `version = "0.1.0"`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/hex-tactics-web.wasm"`, `purity = "pure"`, `permissions = []`), `game/Game.roc` (`program` at `L49-59`, `wants = |_m| "{}"` at `L144-145`, `layout` at `L908-909`, `snapshot` at `L927-928`, `restore` at `L930-931`, `records` at `L1116-1117`, and 19 inline `expect` checks), `game/HexRules.roc` (29 inline `expect` checks; 48 total), `test-web.mjs`, and `program/` / `web/` / `stdio/` build scripts.
- **Census & scheduled CI:** Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; scheduled CI coverage runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).
