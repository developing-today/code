# Bastion Turn

An _Into the Breach_ / _FTL_-inspired deterministic tactical squad roguelike in pure Roc, wrapping:

- `pkgs/id/packages/id-bastion-turn/package.roc` (`Bastion`) — live 4×4 flood-lock forecast, valve sealing, and `Bastion.route` evacuation solver mapped onto the inner `(1..4, 1..4)` zone of the 6×6 battlefield.
- `pkgs/id/packages/id-roguelike/package.roc` (`RunHistory`, `Progression`) — persistent run ledger, death ghost memorials across `retry`, meta-currency shards, perk unlocks, and deterministic seeded sector generation.

Manifest (`app.toml`): `id = "bastion-turn"`, `version = "0.1.0"`, `primary_genre = "tactics"`, `genres = ["tactics", "roguelike", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/bastion-turn"`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/bastion-turn-web.wasm"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`.

Supported surfaces: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`.

## Controls

The tactical view declares a verbatim, state-aware button row for the
default-controls deck. Every label is the exact lowercase command token
the parser accepts, so the deck, the text box and the Quake terminal all
send/type identical text (`[fire-east]`, or unbracketed `fire-east`;
legacy capitalised labels still parse). Only currently-legal actions are
offered: no select button for the selected/dead mech, no move direction
that is blocked or already spent, no fire/push direction without a
target, `[seal]` only on a valve, `[hint] [route]` only while the hint
budget lasts, `[undo]` only after the turn has actually changed, and no
dead `[next]`/`[retry]` mid-sector. A fresh sector opens with
`Buttons: [2] [3] [move-north] [move-east] [move-south] [move-west] [wait] [hint] [route] [end] [quit] [help]`;
sector clear / win / loss narrow to `[next] [retry] [hint] [history] [help]`,
and overlays offer `[back]` plus the other overlays. Typed
`move <x> <y>` / `fire <dir>` / `push <dir>` are unchanged. Junk input —
unknown words, extra words, empty input, illegal or already-done actions
— is an `ERROR:` notice with zero state change: tape, snapshot and
overlay stay byte-identical (`reset junk` cannot wipe a run, `end junk`
cannot advance a turn).

Priced help: `hint`/`route` cost 15 debt each (3 per sector, shared) and
a real `undo` costs 20 debt. Debt survives `reset`, `retry`, `seed`,
`quit` and snapshot restore, and grade/best/`app_result` use the
effective score (raw − debt). Hints are vague (a mech "has a killing
line", never the exact command) and `route` reveals only the route
length and first step — neither is a free oracle. A bare intent redirect
pays no points, so shoving an enemy back and forth cannot farm score,
and shard rewards are claimed once per sector per cycle (turn-0
forfeits pay nothing), so deliberate losses/re-clears cannot farm perks.

| Command                                    | Action                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `select <1-3>`                             | Select active squad mech (`1` Vanguard, `2` Rammer, `3` Mortar)                                                                                                                                                                                                                                                                                                |
| `move <x> <y>`                             | Move selected mech within move range onto an open tile (`0..5`, `0..5`); moving onto its own tile is refused without spending the move                                                                                                                                                                                                                         |
| `fire <dir>`                               | Fire weapon (`n`/`e`/`s`/`w` or full name); deals damage and pushes target 1 tile (`Mortar` arcs over buildings/walls)                                                                                                                                                                                                                                         |
| `push <dir>`                               | Kinetic shove along `<dir>`; displaces target 1 tile, redirecting telegraphed intents and triggering collision/hazard damage (`Mortar` arcs over buildings/walls)                                                                                                                                                                                              |
| `wait`                                     | Hold position and brace (`-1` incoming enemy damage)                                                                                                                                                                                                                                                                                                           |
| `seal`                                     | Seal an active `Bastion` valve (`+`) under the selected mech (`+50` pts, `+1` Grid Power up to max)                                                                                                                                                                                                                                                            |
| `route`                                    | `Bastion.route` length + first step only, full route withheld (1 of 3 hints/sector, +15 debt, shared with `hint`)                                                                                                                                                                                                                                              |
| `hint`                                     | Vague tactical hint (a killing/hazard line exists, a ready seal, or the sector clock) — never the exact command (3/sector, +15 debt; `undo`/`reset` never refund)                                                                                                                                                                                              |
| `move-<dir>` / `fire-<dir>` / `push-<dir>` | Directional forms (`north`/`east`/`south`/`west`); `move-<dir>` advances up to move range, stopping before obstacles — the button-deck forms of move/fire/push                                                                                                                                                                                                 |
| `end`                                      | Resolve all enemy telegraphed intents, tick `Bastion` flood-lock forecast, check clear/defeat                                                                                                                                                                                                                                                                  |
| `undo`                                     | Reset the current turn to its turn-start backup (1 per turn, +20 debt; refused free at an untouched turn start)                                                                                                                                                                                                                                                |
| `next`                                     | Advance to the next sector after a clear; after victory start the next **Ascension** level (win escalates: every enemy +1 HP/level, +50 pts/sector/level, relief reset, shard claims re-armed, debt kept); after a loss, redeploy with **Relief +1** (loss eases: enemies −1 HP/level floor 1, +1 Grid/level, −25 clear bonus/level/sector, max 3, ghost kept) |
| `quit`                                     | Forfeit: recorded loss with death ghost, relief earned for the redeploy; debt and shard claims survive                                                                                                                                                                                                                                                         |
| `retry`                                    | Start a new run on the same seed preserving history, ghosts, shards, perks, debt and shard claims; relief increases only after a recorded loss/forfeit, never for abandoning a live run                                                                                                                                                                        |
| `history`                                  | Toggle the run history, death ghost memorial, shard balance, and perk catalog overlay                                                                                                                                                                                                                                                                          |
| `unlock <perk>`                            | Spend shards on a perk (`armor` 20, `boost` 25, `railgun` 30, `capacitor` 35). Applies immediately only before the squad has moved/acted/taken damage this run (capacitor grants +1 Grid Power, never a refill); otherwise from the next sector                                                                                                                |
| `seed <N>`                                 | Jump to deterministic seed `N` (`0`–`999999`, out-of-range rejected) preserving history/unlocks/debt/shard claims, resetting ascension and relief; an unfinished run is logged `Abandoned` first                                                                                                                                                               |
| `reset`                                    | Redeploy Sector 1 on the same seed preserving history, unlocks, debt, relief, shard claims and ascension — not an amnesty; abandoning a live run is logged `Abandoned`                                                                                                                                                                                         |
| `graph`                                    | Toggle `id.bastion-turn/v1:...` graph triples and `RunHistory` JSONL export                                                                                                                                                                                                                                                                                    |
| `legend`                                   | Toggle ASCII tactical symbol legend                                                                                                                                                                                                                                                                                                                            |
| `help`                                     | Toggle command reference                                                                                                                                                                                                                                                                                                                                       |
| `back` / `close` / `play`                  | Return from any overlay screen to the tactical grid                                                                                                                                                                                                                                                                                                            |
| `records`                                  | _(stdio surface)_ Show canonical JSON records view until the next non-`records` command                                                                                                                                                                                                                                                                        |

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

The `DANGER:` line is always present, alongside always-on `GOAL:`,
`SCORE:` (effective = raw − debt) and `GRADE:` lines. It names real
pressure (Grid Power ≤ 2, a mech at half HP or less, a building/core
targeted while Grid Power is already ≤ 3, lock breach within 2 turns)
and otherwise reads `DANGER: none immediate …`.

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
- `seed`, `sector`, `wave`, `turn`, `phase`, `grid_power`, `max_grid_power`, `score`, `best_score`, `hints_left`, `ascension`, `debt`, `relief`, `effective_score`, `claimed` (additive)
- `bastion_mission`, `bastion_turn`, `bastion_valves`
- `tactics`: `{ shots_fired, pushes_used, bump_damage, hazard_kills, friendly_fire, redirects, valves_sealed, buildings_saved, grid_hits, enemies_defeated }`
- `run_history`: `id.roguelike.ledger/v1` JSON ledger from `RunHistory.encode_ledger_json`
- `stats`: `id.roguelike.stats/v1` aggregate stats from `RunHistory.encode_stats_json`
- `ghosts`: array of `id.roguelike.ghost/v1` markers on the current sector
- `progression`: `id.roguelike.profile/v1` from `Progression.encode_profile_json`
- `graph_records`: array of triple objects with `id` prefixed `id.bastion-turn/v1:...` for sectors, outcomes, death ghosts, and tactics
- `app_result`: `{ app_id: "bastion-turn", result_kind: "completion", players: ["p1"], score (effective), outcome, summary }`

### `wants`

`Game.program.wants` (`game/Game.roc`) returns `{}` — zero runtime capability subscriptions or requests. (`app.toml` declares `permissions = ["graph", "graph.read"]` alongside static `graph_records` output in `records`.)

### `snapshot` / `restore`

Canonical format:

```
BT1:<replay-seed>:<fnv1a_32_hex>:<escaped-command-tape>
```

Enforces `14 <= byte_len <= 8192` (`max_snapshot_bytes = 8192`), canonical decimal `replay_seed < 1000000`, FNV-1a 32-bit hex over `"${replay_seed}:${tape}"`, and a semicolon-delimited escaped command tape with no control bytes. The header retains the seed used to start replay; a later `seed <N>` command stays in the tape and changes the live seed without changing that replay base. Commands are taped in canonical form (button labels, bare digits, and direction shorthands record as the one typed command they mean, e.g. `[fire-east]` / `FIRE E` → `fire east`); junk commands are `ERROR:`s and are not taped. The fresh/default snapshot is byte-identical to the previous format. Replay is authoritative: the FNV is an integrity check, not a signature, so a hand-forged tape earns only what its commands actually earn when replayed (debt, shard claims, relief and ascension are all recomputed) — there is no snapshot state to forge. Legacy checksum-valid tapes that recorded aliases verbatim still restore to their canonical replay. Any malformed, truncated, out-of-range, or checksum-mismatched string strictly falls back to `init(0)`. Recorded attempts also shift the hazard/spawn derivation, so a rematch is a varied board, not an identical replay; a fresh campaign keeps the canonical seed layout.

## Seed-0 Opening (no solution printed)

The opening board below is the fresh seed-0 state; winning lines are
deliberately not printed here (the inline expects play full win and
loss campaigns with typed commands).

```
=== BASTION TURN  S1/4 Canal Break  W1  T0  [in_progress] ===
Grid: [#####] (5/5)  Score: 0  Best: 0  Shards: 0  Runs: 0 (W0 L0)
GOAL: clear Sector 1/4 (Canal Break) - defeat all enemies, keep Grid Power above 0  |  Score: 0  |  Grid Power: 5/5  |  Enemies left: 2  |  Par turn 4 (+10/turn speed bonus)  |  Lock breach from turn 7 (-1 Grid/end-turn)  |  Hints: 3/3  |  Debt: 0  |  Relief: 0
SCORE: 0 effective (raw 0 - debt 0)  |  Best: 0  |  Shards: 0
GRADE: C at current effective score (S>=1100 A>=900 B>=700; hint/route +15 debt, undo +20 debt, relief -25 clear bonus/level/sector)
Lock [Canal]: flood->(2,1)  valves:0/2  turn:0/14
DANGER: none immediate - Grid 5/5, lock breach from turn 7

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
Cmd: select <1-3> | move <x> <y> | fire <dir> | push <dir> | wait | seal | hint | route | end | undo | quit | next | retry | reset | help
Buttons: [2] [3] [move-north] [move-east] [move-south] [move-west] [wait] [hint] [route] [end] [quit] [help]
```

## Verification

Run inside the repo dev shell (e.g., `nix develop ./pkgs/id`) with `roc` and `python3` on `PATH`. `game/Game.roc` defines 51 inline `expect` tests (including full typed-command win and loss playthroughs of seed 0, junk `ERROR:` zero-change, priced hint/undo debt surviving quit/reset/restore, relief easing vs ascension escalation, shard/redirect anti-farming, state-aware lowercase buttons, and legacy alias-tape snapshot restore); `program/build.sh`, `web/build.sh`, and `stdio/build.sh` all delegate to `pkgs/id/scripts/build-midway.sh` (with `web/build.sh` producing `web/bastion-turn-web.wasm`).

```bash
roc test pkgs/id/apps/bastion-turn/game/main.roc
roc check pkgs/id/apps/bastion-turn/program/main.roc
roc check pkgs/id/apps/bastion-turn/web/main.roc
roc check pkgs/id/apps/bastion-turn/stdio/main.roc
bash pkgs/id/apps/bastion-turn/program/build.sh
bash pkgs/id/apps/bastion-turn/web/build.sh
bash pkgs/id/apps/bastion-turn/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app bastion-turn
```

## Manifest & Platforms

`app.toml` declares `[app]` (`id = "bastion-turn"`, `name = "Bastion Turn"`,
`version = "0.1.0"`, `primary_genre = "tactics"`, `genres = ["tactics", "roguelike", "strategy"]`),
`[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`,
`route = "/bastion-turn"`), and `[platforms]` (`supported = ["roc-world", "roc-web-wasm",
"roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/bastion-turn-web.wasm"`,
`purity = "pure"`, `permissions = ["graph", "graph.read"]`). `game/Game.roc:2339` defines
`wants = |_m| "{}"` and all three build scripts delegate to
[`../../scripts/build-midway.sh`](../../scripts/build-midway.sh).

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
  (`Game.stdio_program`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:2338-2339` returns `wants = |_m| "{}"`
  (checked by the inline `expect` at `game/Game.roc:3083-3086`; zero runtime host
  subscriptions or capability requests per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  whereas `app.toml` declares `purity = "pure"` alongside non-empty
  `permissions = ["graph", "graph.read"]` (`Game.program` at `game/Game.roc:19-29`,
  `Game.stdio_program` at `game/Game.roc:31-36`, 51 inline `expect` checks).
