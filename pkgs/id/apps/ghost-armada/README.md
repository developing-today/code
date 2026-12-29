# Ghost Armada

Shared-seed tactical space fleet skirmish arena written in pure Roc with simultaneous multi-replay overlay, built on two shared packages:

- `pkgs/id/packages/id-spatial/` (`GridLine`, `Visibility`, `FieldOfView`, `Fog`) — deterministic `16×10` asteroid and sensor-nebula terrain, line-of-sight blocking, nebula damage dampening, multi-ship sensor FOV union, and persistent Fog-of-War exploration.
- `pkgs/id/packages/id-replay-overlay/` (`Overlay`) — simultaneous multi-ghost attempt timeline, fixed-point playback controls, filtering (`all`, `winners`, `failures`, `last N`), tick interpolation, destruction/failure markers, and canonical `id.replay-overlay/v1` JSON export.

## Multi-Host BBS Fit

Pure, zero-I/O, escape-free line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).
- Zero ANSI escape bytes (`0x1B`) are emitted and every ASCII view stays within 78 columns.

## Manifest & Capabilities

`app.toml` declares app ID `ghost-armada` (`name = "Ghost Armada"`, `version = "0.1.0"`, `primary_genre = "tactics"`, `genres = ["tactics", "strategy", "id-graph", "replay-overlay"]`), program `kind = "roc-world"` (`source = "program/"`), web adapter route `/ghost-armada` (`mode = "adapter"`, `wasm_bundle = "web/ghost-armada-web.wasm"`), `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]` across all 8 declared platforms.

`game/Game.roc:1679` unconditionally emits `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` and carries 48 inline `expect` checks. Note the code-level discrepancy that `app.toml` pairs `purity = "pure"` with `permissions = ["graph", "graph.read"]` even though `wants` emits zero runtime graph capability requests (graph triples are emitted passively inside `records` JSON).

Build scripts (`program/build.sh`, `web/build.sh`, and `stdio/build.sh`) all reject unexpected arguments (`exit 2`) and delegate to [`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Arena & Mechanics

- **16×10 Tactical Grid**: Central asteroid clusters (`#`) block movement and `Visibility` line-of-sight; sensor nebulae (`~`) reduce firing damage by 25% when crossed by `GridLine.trace`. Left (`x=0..3`) and right (`x=12..15`) deployment zones stay clear.
- **100-Point Anti-Cheat Budget**: Up to 10 ships per fleet; `engage` and `step` refuse any fleet failing `budget_valid`.

| Hull        | Glyph | Cost | HP  | ATK | DEF | Range | Speed | Sensor |
| ----------- | ----- | ---- | --- | --- | --- | ----- | ----- | ------ |
| Dreadnought | `D`   | 40   | 90  | 24  | 6   | 5     | 1     | 6      |
| Cruiser     | `C`   | 25   | 56  | 15  | 4   | 4     | 1     | 5      |
| Frigate     | `F`   | 15   | 34  | 10  | 2   | 4     | 2     | 5      |
| Corvette    | `V`   | 10   | 22  | 7   | 1   | 3     | 2     | 6      |

- **Formation Stances**: `wedge` (+2 ATK), `line` (+1 ATK, +1 DEF), `flank` (+2 ATK on outer lanes `y <= 2` or `y >= 7`, else +1), `turtle` (+3 DEF).
- **Standing Orders**: `focus` (lowest-HP visible target), `kite` (maintain optimal range), `rush` (close aggressively, +1 ATK at range <= 2), `screen` (escort heaviest hull for +1 DEF).
- **Campaign**: beat all 4 rival ghosts before 4 strikes (a strike is a loss
  to a seeded rival). Every view shows `GOAL:` / `DANGER:` / `Grade:` lines and
  a verbatim, state-aware `Buttons:` row — each `[label]` is an exact typed
  command, and only commands that do something in the current state appear
  (no dead `engage` on an invalid fleet, no setup buttons mid-battle).
  Each rival beaten raises the **alert level**: later foes get +4 HP/ship per
  alert and +1 ATK per 2 alert. Campaign win/lose locks `engage`/`step` until
  `restart`. Grades run F–S by score (S ≥ 1200, reachable on a strong sweep).
- **Scoring**: first win against each rival pays `100 + surviving HP +
20×rival + 25×alert + speed bonus`; a draw pays 20 once per rival, a loss
  pays 0 and adds a strike. Re-seeding or stance/order/fleet permutations
  against an already-scored rival pay nothing.
- **4 Seeded Rival Fleet Ghosts** (each strictly 100 pts, difficulty ladder) + **Self-Ghosts**:
  1. **Hornet Swarm** (`line` / `rush`): `1C 3F 3V`
  2. **Nebula Corsairs** (`flank` / `kite`): `2C 2F 2V`
  3. **Spear of Vega** (`wedge` / `focus`): `1D 1C 1F 2V`
  4. **Iron Bastion** (`turtle` / `screen`, final boss): `1D 2C 1V`
  - Every completed skirmish saves a **self-ghost** (last 8 retained) selectable via `rival self` / `mirror`. A mirror built from a fleet under 80 pts is an exhibition: token 10 pts, no campaign credit.
  - Fog is real: rival ships outside sensor FOV are hidden, and tick reports count only foes in sensor view (no exact foe HP oracle).
  - Setup (`rival`/`seed`/`preset`/`add`/`remove`/`clear`/`reset`/`restart`) is locked while a battle is live; `stance`/`order` may still change between ticks. Invalid or extra-argument commands change nothing and say so; empty input is `status`.
- **Simultaneous Multi-Replay Overlay**: Both player and rival trajectories are recorded into `Overlay.Timeline` along with exact destruction markers (`X`). Use `overlay` / `replay` commands to scrub ticks, step, adjust playback speed, loop, or filter ghosts.

## Commands

| Command                                                                | Effect                                                               |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------- |
| `engage` / `run`                                                       | Resolve a deterministic simultaneous battle (up to 40 ticks)         |
| `step`                                                                 | Advance the active battle by 1 simultaneous tick                     |
| `rival <1..4\|self>` / `mirror`                                        | Select a seeded rival ghost or your latest self-ghost                |
| `seed <n>`                                                             | Re-seed the `16×10` arena terrain deterministically                  |
| `stance <wedge\|line\|flank\|turtle>`                                  | Set formation stance (alias: `formation`)                            |
| `order <focus\|kite\|rush\|screen>`                                    | Set standing order                                                   |
| `add\|remove <dreadnought\|cruiser\|frigate\|corvette>`                | Edit fleet within the 100-pt anti-cheat budget                       |
| `preset <balanced\|swarm\|brawler\|lancer>`                            | Load a legal 100-pt preset fleet                                     |
| `clear` / `fleet`                                                      | Empty fleet roster / toggle fleet builder & self-ghost view          |
| `overlay` / `replay [tick\|step\|back\|play\|loop\|speed N\|filter F]` | Toggle and control simultaneous multi-replay overlay                 |
| `graph` / `export` / `legend` / `help`                                 | Toggle `id.ghost-armada/v1` triples, export summary, legend, or help |
| `records`                                                              | Toggle raw JSON export (`stdio_program` and `view`)                  |
| `reset` / `restart`                                                    | Restage the current battle / fresh campaign — both keep your setup   |
| `close` / `status`                                                     | Leave an inspect view / show goal + grade                            |
| `next`                                                                 | Advance to the next rival ghost                                      |

## Export & Save Schemas

### `records` JSON

Emits a single valid JSON object including:

- `app_id`: `"ghost-armada"`
- `seed`, `phase`, `wins`, `losses`, `draws`, `skirmishes`, `score`
- `campaign` (`active`/`won`/`lost`), `beaten` (rival ids), `strikes`, `alert`, `grade` (additive; legacy keys unchanged)
- `fleet_cost`, `budget_valid`, `stance`, `order`, `active_rival`, `self_ghosts`
- `los_blocks`, `nebula_hits`, `destruction_markers`
- `replay_overlay`: canonical `id.replay-overlay/v1` JSON from `Overlay.encode_json`
- `graph_records`: `id.ghost-armada/v1:*` triples (`fleet`, `arena`, `overlay`, `ghost:<n>`, `marker:<n>`)
- `app_result`: standard score result (`result_kind: "score"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `GA1:<initial_seed>:<count>:<semicolon_separated_commands>`.
`restore` validates the `GA1` tag, canonical decimal `initial_seed` (`< 1000000`), and `count`, replays every command from `init(initial_seed)` (preserving mid-tape `seed <n>`, `reset`, and `restart` transitions — all are taped, none wipe the tape), and checks `snapshot(replayed) == raw`. Input is canonicalised before taping (lowercase, delimiters/tabs become spaces, runs collapse), so delimiter tricks cannot forge a tape that replays to a different state. Any malformed input falls back cleanly to `init(0)`. Legacy `GA1` tapes still restore; campaign state is derived during replay.

## Verification

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/ghost-armada/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ghost-armada/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ghost-armada/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ghost-armada/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/ghost-armada/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ghost-armada/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ghost-armada/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app ghost-armada
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`, bundle `web/ghost-armada-web.wasm`) targeting the Web Wasm
  ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: [`game/Game.roc`](game/Game.roc) lines 1678–1679
  return `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` (checked by
  inline `expect`s at `game/Game.roc:2468` and `2579`; zero runtime host
  subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  while [`app.toml`](app.toml) lines 22–23 declare `purity = "pure"` alongside
  `permissions = ["graph", "graph.read"]` even though `id.ghost-armada/v1:*`
  triples are emitted passively in `records` JSON (`game/Game.roc:2052`, checked
  at `game/Game.roc:2422`; `Game.program` at `game/Game.roc:143`,
  `Game.stdio_program` at `game/Game.roc:150`, 48 inline `expect` checks).
