# Ember Engine (`ember-engine-idle`)

An unfolding, pure-Roc text incremental game inspired by _A Dark Room_, _Candy Box_, and _Universal Paperclips_. Built on two shared zero-dependency packages:

- `pkgs/id/packages/id-ember-engine/` (`Engine.roc`) — pure kiln, fuel, bellows, ore, wood, ingots, bounded `advance` ticks (1..60), and canonical inner `EE1:` workshop snapshots.
- `pkgs/id/packages/id-economy/` (`Currency.roc`) — integer minor-unit ledger conserving `SCR`, `IRN`, `GLS`, `COL`, and `REL` across `treasury`, `hearth`, and `beacon` escrow accounts with continuous `Currency.conserved` verification.

## Manifest Contract (`app.toml`)

- **App ID / Version**: `ember-engine-idle` (`0.1.0`), genres `incremental`, `bbs-door`, `strategy` (`primary_genre = "incremental"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/ember-engine-idle"`, `wasm_bundle = "web/ember-engine-idle-web.wasm"` (built via `bash web/build.sh`)
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "text"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (note: `game/Game.roc` emits `wants = |_m| "{\"v\":1,\"subscribe\":[],\"requests\":[]}"` with pure `graph_records` exported in `records`)

## Multi-Host Fit

Pure, zero-I/O, escape-free (`0x1B`-free, <= 78 cols) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).

## Unfolding Phases

1. **Phase I — Hearth**: Begin with a dim ember in the ash (`warmth 20/100`). Stoke the hearth (`stoke` / `s`), gather ore, wood, and scrap (`gather` / `g`), split fuel (`fuel` / `f`), and keep warmth above 0. Gather 6 ore and 4 wood to build the kiln (`build kiln`).
2. **Phase II — Workshop & Gatherers**: Building the kiln attracts 2 wandering survivors and unfolds automated production: `build bellows` (2x smelting rate), `build trap` (passive `SCR`), `build hut` (+2 workers, up to 3 huts), `build smelter` (auto-refines `IRN` & buffers warmth), `build forge`, worker assignment (`assign <gather|fuel|smith|scout|idle> [n]`), `craft iron|glass|coil`, and `salvage [n]`.
3. **Phase III — Expeditions**: Unlocks when you build the forge or hit the 20 lifetime ingot milestone (`Engine.milestone`). Dispatch seeded scouting trips (`scout short`, `scout deep`) using deterministic xorshift64 RNG for relics (`REL`), glass (`GLS`), coils (`COL`), and scrap (`SCR`), balancing heat risk against reward. Trade at `trade relic` or `trade iron`.
4. **Phase IV — Signal Beacon**: Unlocks after 2 expeditions (or holding 2 `REL` + 1 `COL`). Escrow all three Beacon assemblies into the conserved `beacon` ledger account (`beacon frame`, `beacon lens`, `beacon core`), then `ignite` at `warmth >= 40` and `fuel >= 2` to win (`outcome: "won"`, `beacon_lit: true`). Continue endlessly or run `next` (alias `prestige`) for a harder prestige run: permanent warmth/gather bonuses, but colder ash chills each gather further (up to +3).

The main view always shows a live `Score … | Goal: …` line (current objective with have/need counts), a `! DANGER`/`! WARNING` line when warmth is low/cold or the kiln is fuel-starved, and the button row `[Stoke] [Gather] [Fuel] [Hint] [Next] [Reset]` for host default-controls decks, text boxes, and Quake-style terminals (also appended to inspection views; `records` stays pure JSON). Button labels and word aliases (`s`, `collect`, `inv`, `wait`, `b kiln`, …) are canonicalised before dispatch and command-log recording, so every spelling replays as one canonical tape entry.

## Controls

| Command                                                   | Effect                                                       |
| --------------------------------------------------------- | ------------------------------------------------------------ |
| `stoke` / `s`                                             | Burn 1 wood/fuel to warm the hearth and gain embers (cold ash fans back to 10 warmth only) |
| `gather` / `g`                                            | `Engine.gather`: +3 ore, +2 wood, +SCR (chills warmth)       |
| `fuel` / `f`                                              | `Engine.fuel`: 1 wood -> +4 fuel & +6 warmth                 |
| `advance [1..60]` / `wait` / `w` / `tick` / `t`           | Step kiln smelting, traps, workers, smelters, and cooling    |
| `build kiln\|bellows\|trap\|hut\|smelter\|forge`          | Construct workshop upgrades                                  |
| `assign <gather\|fuel\|smith\|scout\|idle> [n]`           | Assign or reset workshop workers                             |
| `craft iron\|glass\|coil`                                 | Refine `IRN`, blow `GLS`, wind `COL`                         |
| `salvage [n]`                                             | Convert 1..20 available ingots into +3 `SCR` each            |
| `scout [short\|deep]`                                     | Seeded expedition for `REL`, `GLS`, `COL`, and `SCR`         |
| `trade relic\|iron`                                       | `1 REL -> 4 SCR + 1 GLS` or `4 SCR -> 1 IRN`                 |
| `beacon frame\|lens\|core`                                | Escrow Signal Beacon assemblies into `beacon` account        |
| `ignite`                                                  | Ignite the assembled Signal Beacon (warmth >= 40, fuel >= 2) |
| `next` / `n` / `prestige`                                 | After victory: harder prestige run (warmth & gather bonuses, colder ash); before victory, names the remaining goal |
| `hint` / `h`                                              | Name the exact next objective command with have/need counts  |
| `seed <n>`                                                | Fresh deterministic seed `n mod 1_000_000` (prestige cleared) |
| `ledger` / `inv` / `beacon` / `graph` / `legend` / `help` | Toggle inspection panels                                     |
| `records`                                                 | Toggle raw JSON export (`stdio_program` and `view`)          |
| `reset`                                                   | Restart the current seed's run, preserving prestige & victories |

## Export & Save Schemas

### `records` JSON

Single valid JSON line containing:

- `app_id`: `"ember-engine-idle"`
- `seed`, `phase`, `phase_name`, `warmth`, `max_warmth`, `embers`, `ore`, `wood`, `fuel`, `ingots`, `total_ingots`, `ticks`
- `scrap`, `iron`, `glass`, `coils`, `relics`
- `workers_total`, `traps`, `huts`, `smelters`, `forges`, `kiln`, `bellows`, `expeditions`
- `beacon_frame`, `beacon_lens`, `beacon_core`, `beacon_lit`, `prestige`, `victory_count`, `score`
- `conserved`: boolean from `Currency.conserved(m.bank)`
- `engine_snapshot`: inner `id-ember-engine` `EE1:...` token
- `graph_records`: `id.ember-engine-idle/v1:...` triples for hearth state, milestones (`kiln`, `bellows`, `twenty_ingots`, `forge`, `expedition`, `beacon_lit`), and resource balances
- `app_result`: standard completion block (`result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `EE1:<seed>:<command_count>:<semicolon_separated_commands>` with canonical command spellings (aliases/button labels are canonicalised before recording). `reset` appends to the existing tape so replay reconstructs the preserved prestige level (only a full tape starts a fresh log).
`restore` validates the `EE1` header, canonical decimal `seed` (`< 1000000`) and `command_count`, replays every command from `init(seed)`, and checks the replayed snapshot against the canonicalised tape — so legacy tapes recorded with aliases (`s`, `g`, `inv`, `wait`, `b kiln`) still restore exactly. Any malformed or tampered token falls back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/ember-engine-idle/game/main.roc
roc check pkgs/id/apps/ember-engine-idle/program/main.roc
roc check pkgs/id/apps/ember-engine-idle/web/main.roc
roc check pkgs/id/apps/ember-engine-idle/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app ember-engine-idle
```

- **Tests**: 46 authored `expect` tests in `game/Game.roc`, including button-row/score/goal/danger view, hint objectives, alias canonicalisation, legacy alias-tape restore, `next`/prestige, prestige-preserving reset, and colder-ash prestige gathers.
- **Status**: Ready to be cataloged as a `featured` unfolding incremental game.
