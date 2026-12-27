# Bastion Turn

An _Into the Breach_ / _FTL_-inspired deterministic tactical squad roguelike in pure Roc, wrapping:

- `pkgs/id/packages/id-bastion-turn/package.roc` (`Bastion`) — live 4×4 flood-lock forecast, valve sealing, and `Bastion.route` evacuation solver mapped onto the inner `(1..4, 1..4)` zone of the 6×6 battlefield.
- `pkgs/id/packages/id-roguelike/package.roc` (`RunHistory`, `Progression`) — persistent run ledger, death ghost memorials across `retry`, meta-currency shards, perk unlocks, and deterministic seeded sector generation.

Manifest (`app.toml`): `id = "bastion-turn"`, `version = "0.1.0"`, `primary_genre = "tactics"`, `genres = ["tactics", "roguelike", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/bastion-turn"`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/bastion-turn-web.wasm"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`.

Supported surfaces: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`.

## Controls

The tactical view declares a button row for the default-controls deck —
`Buttons: [1] [2] [3] [Move-North] … [Fire-East] … [Push-West] [Wait] [Seal] [Hint] [Route] [End] [Undo] [Next] [Retry] [Help]`
while a sector is live (dropping `[Hint] [Route]` once the sector's hint
budget is spent), narrowing to `[Next] [Retry] [Hint] [Help]` on a
sector clear and on a win/loss. Every label is a command verbatim: the
deck sends the bracketed label, and the Quake terminal accepts the same
text typed (`[Fire-East]`, or unbracketed `fire-east`), case-insensitively.
Typed `move <x> <y>` / `fire <dir>` / `push <dir>` are unchanged. Extra
words are rejected with a usage notice and do nothing (`reset junk`
cannot wipe a run, `end junk` cannot advance a turn), and empty input
explains itself instead of silently doing nothing.

| Command                   | Action                                                                                                                                                            |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `select <1-3>`            | Select active squad mech (`1` Vanguard, `2` Rammer, `3` Mortar)                                                                                                   |
| `move <x> <y>`            | Move selected mech within move range onto an open tile (`0..5`, `0..5`); moving onto its own tile is refused without spending the move                            |
| `fire <dir>`              | Fire weapon (`n`/`e`/`s`/`w` or full name); deals damage and pushes target 1 tile (`Mortar` arcs over buildings/walls)                                            |
| `push <dir>`              | Kinetic shove along `<dir>`; displaces target 1 tile, redirecting telegraphed intents and triggering collision/hazard damage (`Mortar` arcs over buildings/walls) |
| `wait`                    | Hold position and brace (`-1` incoming enemy damage)                                                                                                              |
| `seal`                    | Seal an active `Bastion` valve (`+`) under the selected mech (`+50` pts, `+1` Grid Power up to max)                                                               |
| `route`                   | Display `Bastion.route` shortest flood-lock evacuation hint (spends 1 of the sector's 3 hints, shared with `hint`)                                                 |
| `hint`                    | Tactical hint: a killing shot if one exists, else a hazard push, a ready seal, or the sector clock (3 per sector, shared with `route`; `undo` does not refund)     |
| `move-<dir>` / `fire-<dir>` / `push-<dir>` | Directional forms (`north`/`east`/`south`/`west`); `move-<dir>` advances up to move range, stopping before obstacles — the button-deck forms of move/fire/push |
| `end`                     | Resolve all enemy telegraphed intents, tick `Bastion` flood-lock forecast, check clear/defeat                                                                     |
| `undo`                    | Reset the current turn to its turn-start backup (1 per turn)                                                                                                      |
| `next`                    | Advance to the next sector after a clear; after victory start the next **Ascension** level (same seed, every enemy +1 HP per level, +50 pts per sector clear per level, history/unlocks kept); after a loss, rematch the same seed/ascension with the death ghost kept |
| `retry`                   | Start a new run on the same seed while preserving `RunHistory`, death ghosts, shards, and unlocked perks                                                          |
| `history`                 | Toggle the run history, death ghost memorial, shard balance, and perk catalog overlay                                                                             |
| `unlock <perk>`           | Spend shards on a perk (`armor` 20, `boost` 25, `railgun` 30, `capacitor` 35). Applies immediately only before the squad has moved/acted/taken damage this run (capacitor grants +1 Grid Power, never a refill); otherwise from the next sector |
| `seed <N>`                | Jump to deterministic seed `N` (`0`–`999999`, out-of-range rejected) preserving history/unlocks, resetting ascension; an unfinished run is logged `Abandoned` first |
| `reset`                   | Full clean reset to `init(seed)`                                                                                                                                  |
| `graph`                   | Toggle `id.bastion-turn/v1:...` graph triples and `RunHistory` JSONL export                                                                                       |
| `legend`                  | Toggle ASCII tactical symbol legend                                                                                                                               |
| `help`                    | Toggle command reference                                                                                                                                          |
| `back` / `close` / `play` | Return from any overlay screen to the tactical grid                                                                                                               |
| `records`                 | _(stdio surface)_ Show canonical JSON records view until the next non-`records` command                                                                           |

### Displacement & Hazard Physics

- Pushing an enemy into a **wall `#`**, **rim boundary**, or **structure `B`/`C`** deals `+1` bump damage (structures also lose `1` Grid Power).
- Pushing an enemy into **another enemy** deals `+1` bump damage to **both** and tracks friendly-fire combos.
- Pushing an enemy into **flood/acid `~`** deals `+2` hazard damage.
- Pushing an enemy into a **chasm `^`** instantly kills non-boss enemies (`-3` HP to the Dreadnought boss).
- Redirecting an enemy's telegraphed attack vector off-axis increments `redirects` and can trigger friendly fire during the enemy phase.

## Tactical Legend

| Symbol          | Meaning                                                                     |
| --------------- | --------------------------------------------------------------------------- |
| `1` `2` `3`     | Player mechs (`*` selected, `.` done, `!` targeted)                         |
| `E` `V` `T` `D` | Enemies: Raider (`E`), Spitter (`V`), Brute (`T`), Dreadnought boss (`D`)   |
| `^` `>` `v` `<` | Enemy telegraphed intent direction beside unit                              |
| `B` / `b`       | Grid Building (intact / damaged)                                            |
| `C` / `c`       | Power Core (intact / damaged)                                               |
| `#`             | Impassable wall (bump `+1` dmg)                                             |
| `~` / `~?`      | Flood/acid hazard (`+2` push dmg) / next `Bastion` flood-lock pulse warning |
| `^`             | Chasm pit (instant kill non-boss, `-3` boss)                                |
| `+`             | Unsealed `Bastion` valve (`seal` for `+50` pts & `+1` Grid Power)           |
| `G`             | Death ghost memorial from a previous failed run on this sector              |
| `!`             | Tile targeted by an enemy intent                                            |

## Sector Timeline

| Sector | Name          | `Bastion.Mission` | Threats                                          |
| ------ | ------------- | ----------------- | ------------------------------------------------ |
| 1/4    | Canal Break   | `Canal`           | Raider#1, Spitter#2                              |
| 2/4    | Relay Ridge   | `Relay`           | Raider#1, Spitter#2, Raider#3                    |
| 3/4    | Tidegate Lock | `Tidegate`        | Brute#1, Spitter#2, Raider#3                     |
| 4/4    | Bastion Spire | `Tidegate`        | Dreadnought (boss), Brute#2, Spitter#3, Raider#4 |

Clearing Sector 4 records a `Cleared` attempt in `RunHistory`, advances `max_ascension`, and awards victory meta-currency shards via `Progression.compute_meta_reward`.

### Sector clock, scoring, and feedback

Each sector runs against an arcade clock shown in the goal line. **Par**
is turn `3 + sector` (Sector 1: turn 4, Sector 4: turn 7, counted in
elapsed end-turns); clearing at or under par adds a **speed bonus** of
`+10` pts per turn under par on top of the clear bonus
(`100 + 20×Grid Power + 15×structures saved`). From the **lock breach**
turn (`6 + sector`; Sector 1: turn 7) every `end` while enemies remain
costs `1` Grid Power, so a sector cannot be stalled forever behind
parked enemies — valves are finite, breach pressure is not. A sector
already emptied by the flood surge still clears; breach never steals a
finished clear. Victory reports the final score with a grade
(`S` ≥ 1100, `A` ≥ 900, `B` ≥ 700, else `C`); defeat reports final and
best score. Fire/push notices carry the points just earned (`+25 pts`).

The `DANGER:` line fires only on real pressure: Grid Power ≤ 2, a mech
at half HP or less, a building/core targeted while Grid Power is
already ≤ 3, or lock breach within 2 turns. A targeted building at full
Grid Power is the normal opening position and does not cry wolf.

Terminal states resolve the moment a player action creates them, not
only at `end`: pushing an enemy through a building at Grid Power 1
collapses the grid immediately (it cannot be sealed back above 0), a
pyrrhic clear at Grid Power 0 is a loss, and if the selected mech dies
selection hands over to the first living mech. A mech that has already
acted cannot also `wait`-brace or `seal` in the same turn.

## Export Schemas

### `records` JSON

`Game.program.records` (and the `records` inspection command in `Game.stdio_program`, which remains active until any other command is entered) emits valid JSON containing:

- `app_id`: `"bastion-turn"`
- `seed`, `sector`, `wave`, `turn`, `phase`, `grid_power`, `max_grid_power`, `score`, `best_score`, `hints_left`, `ascension`
- `bastion_mission`, `bastion_turn`, `bastion_valves`
- `tactics`: `{ shots_fired, pushes_used, bump_damage, hazard_kills, friendly_fire, redirects, valves_sealed, buildings_saved, grid_hits, enemies_defeated }`
- `run_history`: `id.roguelike.ledger/v1` JSON ledger from `RunHistory.encode_ledger_json`
- `stats`: `id.roguelike.stats/v1` aggregate stats from `RunHistory.encode_stats_json`
- `ghosts`: array of `id.roguelike.ghost/v1` markers on the current sector
- `progression`: `id.roguelike.profile/v1` from `Progression.encode_profile_json`
- `graph_records`: array of triple objects with `id` prefixed `id.bastion-turn/v1:...` for sectors, outcomes, death ghosts, and tactics
- `app_result`: `{ app_id: "bastion-turn", result_kind: "completion", players: ["p1"], score, outcome, summary }`

### `wants`

`Game.program.wants` (`game/Game.roc`) returns `{"v":1,"subscribe":[],"requests":[]}` — zero runtime capability subscriptions or requests. (`app.toml` declares `permissions = ["graph", "graph.read"]` alongside static `graph_records` output in `records`.)

### `snapshot` / `restore`

Canonical format:

```
BT1:<seed>:<fnv1a_32_hex>:<escaped-command-tape>
```

Enforces `14 <= byte_len <= 8192` (`max_snapshot_bytes = 8192`), canonical decimal `seed < 1000000`, FNV-1a 32-bit hex over `"${seed}:${tape}"`, and a semicolon-delimited escaped command tape. Commands are taped in canonical form (button labels, bare digits, and direction shorthands record as the one typed command they mean, e.g. `[Fire-East]` / `FIRE E` → `fire east`), including rejected commands, so replay reproduces the exact notices and state. Restore accepts an exact `snapshot(replayed) == raw` round-trip, and also legacy checksum-valid tapes that recorded aliases verbatim (their replay records exactly the canonical form of the taped commands). Any malformed, truncated, out-of-range, or checksum-mismatched string strictly falls back to `init(0)`.

## Verified Seed-0 Run

Captured from the compiled `x64musl` binary built from `stdio/main.roc`:

```
printf 'select 3\nmove 1 2\npush east\nend\nroute\nrecords\n' | bastion-turn-stdio
```

Initial board (turn 0):

```
=== BASTION TURN  S1/4 Canal Break  W1  T0  [in_progress] ===
Grid: [#####] (5/5)  Score: 0  Best: 0  Shards: 0  Runs: 0 (W0 L0)
GOAL: clear Sector 1/4 (Canal Break) - defeat all enemies, keep Grid Power above 0  |  Score: 0  |  Grid Power: 5/5  |  Enemies left: 2  |  Par turn 4 (+10/turn speed bonus)  |  Lock breach from turn 7 (-1 Grid/end-turn)  |  Hints: 3/3
Lock [Canal]: flood->(2,1)  valves:0/2  turn:0/14

   0  1  2  3  4  5
0  .  .  #  .  .  .
1  .  1* ~? .  .  .
2  .  +  B! E< ~  .
3  .  2  .  C! .  V<
4  .  3  .  B  ^  .
5  .  .  .  .  .  .

Squad:
  *1 Vanguard (1,1) HP 3/3 MV 2 DMG 2 [ready]
   2 Rammer (1,3) HP 4/4 MV 2 DMG 1 [ready]
   3 Mortar (1,4) HP 2/2 MV 2 DMG 2 [ready]
Enemies (telegraphed intents):
  E< Raider#1 (3,2) HP 2/2 -> (2,2) 1dmg
  V< Spitter#2 (5,3) HP 2/2 -> (3,3) 1dmg
Notice: Sector 1/4: Canal Break. Stop enemy intents before Grid Power hits 0.
Cmd: select <1-3> | move <x> <y> | fire <dir> | push <dir> | wait | seal | hint | end | undo | next | retry | help
Buttons: [1] [2] [3] [Move-North] [Move-East] [Move-South] [Move-West] [Fire-North] [Fire-East] [Fire-South] [Fire-West] [Push-North] [Push-East] [Push-South] [Push-West] [Wait] [Seal] [Hint] [Route] [End] [Undo] [Next] [Retry] [Help]
```

After `select 3`, `move 1 2`, `push east` (Mortar arcs over `B!` at `(2,2)` and drowns `Raider#1` in flood `~` at `(4,2)`), `end` (Spitter#2 damages Core `C!` -> `c!`), and `route`:

```
=== BASTION TURN  S1/4 Canal Break  W1  T1  [in_progress] ===
Grid: [####-] (4/5)  Score: 35  Best: 35  Shards: 0  Runs: 0 (W0 L0)
GOAL: clear Sector 1/4 (Canal Break) - defeat all enemies, keep Grid Power above 0  |  Score: 35  |  Grid Power: 4/5  |  Enemies left: 1  |  Par turn 4 (+10/turn speed bonus)  |  Lock breach from turn 7 (-1 Grid/end-turn)  |  Hints: 3/3
Lock [Canal]: flood->none  valves:0/2  turn:1/14

   0  1  2  3  4  5
0  .  .  #  .  .  .
1  .  1  .  .  .  .
2  .  3* B  +  ~  .
3  .  2  .  c! .  V<
4  .  .  .  B  ^  .
5  .  .  .  .  .  .

Squad:
   1 Vanguard (1,1) HP 3/3 MV 2 DMG 2 [ready]
   2 Rammer (1,3) HP 4/4 MV 2 DMG 1 [ready]
  *3 Mortar (1,2) HP 2/2 MV 2 DMG 2 [ready]
Enemies (telegraphed intents):
  V< Spitter#2 (5,3) HP 2/2 -> (3,3) 1dmg
Notice: Bastion.route (11 steps): E->Wait->E->S->Seal->N->W->W->S->Seal->N
Cmd: select <1-3> | move <x> <y> | fire <dir> | push <dir> | wait | seal | hint | end | undo | next | retry | help
Buttons: [1] [2] [3] [Move-North] [Move-East] [Move-South] [Move-West] [Fire-North] [Fire-East] [Fire-South] [Fire-West] [Push-North] [Push-East] [Push-South] [Push-West] [Wait] [Seal] [Hint] [Route] [End] [Undo] [Next] [Retry] [Help]
```

`records` JSON excerpt (validated via `python3 -m json.tool`):

```json
{
  "app_id": "bastion-turn",
  "seed": 0,
  "sector": 1,
  "wave": 1,
  "turn": 1,
  "phase": "in_progress",
  "grid_power": 4,
  "max_grid_power": 5,
  "score": 35,
  "best_score": 0,
  "bastion_mission": "Canal",
  "bastion_turn": 1,
  "bastion_valves": 0,
  "tactics": { "shots_fired": 0, "pushes_used": 1, "bump_damage": 0, "hazard_kills": 1, "friendly_fire": 0, "redirects": 1, "valves_sealed": 0, "buildings_saved": 0, "grid_hits": 1, "enemies_defeated": 1 },
  "graph_records": [
    { "id": "id.bastion-turn/v1:sector:1:Canal", "subject": "sector:1", "predicate": "mission", "object": "Canal" },
    { "id": "id.bastion-turn/v1:outcome:0:1", "subject": "run:0", "predicate": "phase", "object": "in_progress" },
    { "id": "id.bastion-turn/v1:tactic:pushes:0:1", "subject": "run:0", "predicate": "pushes_used", "object": "1" },
    { "id": "id.bastion-turn/v1:tactic:bumps:0:1", "subject": "run:0", "predicate": "bump_damage", "object": "0" },
    { "id": "id.bastion-turn/v1:tactic:redirects:0:1", "subject": "run:0", "predicate": "redirects", "object": "1" },
    { "id": "id.bastion-turn/v1:tactic:hazards:0:1", "subject": "run:0", "predicate": "hazard_kills", "object": "1" }
  ],
  "app_result": { "app_id": "bastion-turn", "result_kind": "completion", "players": ["p1"], "score": 35, "outcome": "in_progress", "summary": "Bastion Turn in_progress, sector 1/4, score 35, grid 4/5" }
}
```

## Verification

Run inside the repo dev shell (e.g., `nix develop ./pkgs/id`) with `roc` and `python3` on `PATH`. `game/Game.roc` defines 45 inline `expect` tests (including full typed-command win and loss playthroughs of seed 0, extra-word/empty-input rejection, the hint budget, ascension/rematch, and legacy alias-tape snapshot restore); `web/build.sh` delegates to `pkgs/id/scripts/build-midway.sh` to build `web/bastion-turn-web.wasm` (no `program/build.sh` or `stdio/build.sh` scripts exist).

```bash
roc test pkgs/id/apps/bastion-turn/game/main.roc
roc check pkgs/id/apps/bastion-turn/program/main.roc
roc check pkgs/id/apps/bastion-turn/web/main.roc
roc check pkgs/id/apps/bastion-turn/stdio/main.roc
bash pkgs/id/apps/bastion-turn/web/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app bastion-turn
```
