# Ember Engine (`ember-engine-idle`)

An unfolding, pure-Roc text incremental game inspired by _A Dark Room_, _Candy Box_, and _Universal Paperclips_. Built on two shared zero-dependency packages:

- `pkgs/id/packages/id-ember-engine/` (`Engine.roc`) — pure kiln, fuel, bellows, ore, wood, ingots, bounded `advance` ticks (1..60), and canonical inner `EE1:` workshop snapshots.
- `pkgs/id/packages/id-economy/` (`Currency.roc`) — integer minor-unit ledger conserving `SCR`, `IRN`, `GLS`, `COL`, and `REL` across `treasury`, `hearth`, and `beacon` escrow accounts with continuous `Currency.conserved` verification.

## Manifest Contract (`app.toml`)

- **App ID / Name / Version**: `ember-engine-idle` (`name = "Ember Engine"`, `0.1.0`), genres `incremental`, `bbs-door`, `strategy` (`primary_genre = "incremental"`)
- **Program Entry**: `[program] kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `[interfaces.web] mode = "adapter"`, `route = "/ember-engine-idle"`, `wasm_bundle = "web/ember-engine-idle-web.wasm"` (built via `nix develop ./pkgs/id --command bash pkgs/id/apps/ember-engine-idle/web/build.sh`)
- **Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "text"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (note: `game/Game.roc:1461` emits `wants = |_m| "{}"` with pure `graph_records` exported in `records`; no host capability requests are emitted at runtime)

## Multi-Host Fit

Pure, zero-I/O, escape-free (`0x1B`-free, <= 78 cols) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` + `program/build.sh` — `roc-world` platform entrypoint (`Game.program`; `build.sh` delegates to `pkgs/id/scripts/build-midway.sh` -> `program/ember-engine-idle.wasm`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`; `build.sh` delegates to `pkgs/id/scripts/build-midway.sh` -> `web/ember-engine-idle-web.wasm`).
- `stdio/main.roc` + `stdio/build.sh` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export; `build.sh` delegates to `pkgs/id/scripts/build-midway.sh` -> `stdio/ember-engine-idle-stdio`).

## Unfolding Phases

1. **Phase I — Hearth**: Begin with a dim ember in the ash (`warmth 20/100`). Stoke the hearth (`stoke` / `s`, banking embers), gather ore, wood, and scrap (`gather` / `g`), split fuel (`fuel` / `f`, +1 warmth), and keep warmth above 0. A cold hearth stops idle work and relights only by spending embers (`5 + prestige`, capped at 10); cold with too few embers **loses the run** (grade F, `outcome: "lost"`) — `reset` restarts with prestige/victories kept. Gather 6 ore and 4 wood to build the kiln (`build kiln`).
2. **Phase II — Workshop & Gatherers**: Building the kiln attracts 2 wandering survivors and unfolds automated production: `build bellows` (2x smelting rate), `build trap` (passive `SCR`), `build hut` (+2 workers, up to 3 huts), `build smelter` (auto-refines `IRN` & buffers warmth), `build forge`, worker assignment (`assign <gather|fuel|smith|scout|idle> [n]`), `craft iron|glass|coil`, and `salvage [n]`.
3. **Phase III — Expeditions**: Unlocks when you build the forge or hit the 20 lifetime ingot milestone (`Engine.milestone`). Dispatch seeded scouting trips (`scout short`, `scout deep`) using deterministic xorshift64 RNG for relics (`REL`), glass (`GLS`), coils (`COL`), and scrap (`SCR`), balancing heat risk against reward. Trade at `trade relic` or `trade iron`.
4. **Phase IV — Signal Beacon**: Unlocks after 2 expeditions (or holding 2 `REL` + 1 `COL`). Escrow all three Beacon assemblies into the conserved `beacon` ledger account (`beacon frame`, `beacon lens`, `beacon core`), then `ignite` at `warmth >= 40 + 5*prestige` (capped at 60) and `fuel >= 2` to win (`outcome: "won"`, `beacon_lit: true`, with grade/score/ticks feedback). Continue endlessly or run `next` (alias `prestige` / `p`) for a harder prestige run: warmth/gather bonuses, but colder ash chills each gather (up to +3) and `advance`, relight costs more embers, ignition needs more warmth, and the expedition RNG is offset so the same seed scouts differently.

The main view always shows a live `Score … | Grade … | Goal: …` line (grade `-`/D/C/B/A/S from this run's score, F when lost; current objective with have/need counts), a `! DANGER`/`! WARNING` line when warmth is low/cold, embers are too few to relight, or the kiln is fuel-starved, and the declared button row `Buttons: [stoke] [gather] [fuel] [hint] [next] [reset]` for host default-controls decks, text boxes, and Quake-style terminals (also appended to inspection views; `records` stays pure JSON). Button labels verbatim (`[stoke]`, `[Gather]`, …), capitals, and word aliases (`s`, `collect`, `inv`, `wait`, `b kiln`, …) are canonicalised before dispatch and command-log recording, so every surface/spelling replays as one canonical tape entry. Empty input and bare `build`/`craft`/`trade`/`assign` get usage feedback instead of silence.

## Controls

| Command                                                   | Effect                                                                                                                           |
| --------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `stoke` / `s`                                             | Burn 1 wood/fuel to warm the hearth and bank embers; cold ash relights to 10 warmth for `5+prestige` embers (too few = run lost) |
| `gather` / `g`                                            | `Engine.gather`: +3 ore, +2 wood, +SCR (chills warmth)                                                                           |
| `fuel` / `f`                                              | `Engine.fuel`: 1 wood -> +4 fuel & +1 warmth (refused when cold)                                                                 |
| `advance [1..60]` / `wait` / `w` / `tick` / `t`           | Step kiln smelting, traps, workers, smelters, and cooling (stopped when cold; buffers slow cooling, never heat)                  |
| `build kiln\|bellows\|trap\|hut\|smelter\|forge`          | Construct workshop upgrades                                                                                                      |
| `assign <gather\|fuel\|smith\|scout\|idle> [n]`           | Assign or reset workshop workers                                                                                                 |
| `craft iron\|glass\|coil`                                 | Refine `IRN`, blow `GLS`, wind `COL`                                                                                             |
| `salvage [n]`                                             | Convert 1..20 available ingots into +3 `SCR` each                                                                                |
| `scout [short\|deep]`                                     | Seeded expedition for `REL`, `GLS`, `COL`, and `SCR`                                                                             |
| `trade relic\|iron`                                       | `1 REL -> 4 SCR + 1 GLS` or `4 SCR -> 1 IRN`                                                                                     |
| `beacon frame\|lens\|core`                                | Escrow Signal Beacon assemblies into `beacon` account                                                                            |
| `ignite`                                                  | Ignite the assembled Signal Beacon (warmth >= 40+5*prestige, fuel >= 2)                                                          |
| `next` / `n` / `prestige`                                 | After victory: harder prestige run (warmth & gather bonuses, colder ash); before victory, names the remaining goal               |
| `hint` / `h`                                              | Name the exact next objective command with have/need counts                                                                      |
| `seed <n>`                                                | Fresh deterministic seed `n mod 1_000_000` (prestige cleared)                                                                    |
| `ledger` / `inv` / `beacon` / `graph` / `legend` / `help` | Toggle inspection panels                                                                                                         |
| `records`                                                 | Toggle raw JSON export (same toggling/taped path on stdio, text, terminal)                                                       |
| `reset`                                                   | Restart the current seed's run, preserving prestige & victories                                                                  |

## Export & Save Schemas

### `records` JSON

Single valid JSON line containing:

- `app_id`: `"ember-engine-idle"`
- `seed`, `phase`, `phase_name`, `warmth`, `max_warmth`, `embers`, `ore`, `wood`, `fuel`, `ingots`, `total_ingots`, `ticks`
- `scrap`, `iron`, `glass`, `coils`, `relics`
- `workers_total`, `traps`, `huts`, `smelters`, `forges`, `kiln`, `bellows`, `expeditions`
- `beacon_frame`, `beacon_lens`, `beacon_core`, `beacon_lit`, `prestige`, `victory_count`, `score`, `grade`, `lost`, `relight_cost`
- `conserved`: boolean from `Currency.conserved(m.bank)`
- `engine_snapshot`: inner `id-ember-engine` `EE1:...` token
- `graph_records`: `id.ember-engine-idle/v1:...` triples for hearth state, milestones (`kiln`, `bellows`, `twenty_ingots`, `forge`, `expedition`, `beacon_lit`), and resource balances
- `app_result`: standard completion block (`result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `EE1:<seed>:<command_count>:<semicolon_separated_commands>` with canonical command spellings (aliases/button labels are canonicalised before recording). `reset` appends to the existing tape so replay reconstructs the preserved prestige level; a full-tape (2000-command) reset starts a fresh log and moves prestige/victories into an `EE2:<seed>:<base_prestige>:<base_victory>:<count>:<tape>` header so restore still reconstructs them exactly.
`restore` validates the `EE1`/`EE2` header, canonical decimal `seed` (`< 1000000`), header prestige/victory bounds, and `command_count`, replays every command from `init(seed)` (or the EE2 prestige base), and checks the replayed snapshot against the canonicalised tape — so legacy EE1 tapes recorded with aliases (`s`, `g`, `inv`, `wait`, `b kiln`) still restore exactly. Any malformed or tampered token falls back cleanly to `init(0)`.

## Verification

From the repository root inside the pinned `pkgs/id` Nix development shell:

```bash
nix develop ./pkgs/id --command roc test pkgs/id/apps/ember-engine-idle/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ember-engine-idle/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ember-engine-idle/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/ember-engine-idle/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/ember-engine-idle/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ember-engine-idle/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ember-engine-idle/stdio/build.sh
python3 -I pkgs/id/scripts/roc_app_census.py --check --app ember-engine-idle
```

- **Tests**: 53 authored `expect` blocks in `game/Game.roc`, including a full win (grade/score feedback) and a full lose (cold hearth, ember reserve drained, grade F, reset recovery), declared `Buttons:` row verbatim/bracketed labels, cold-hearth idle stop, no-free-heating regressions, EE2 full-tape-reset restore, prestige escalation (hotter ignite, pricier relight, offset scout RNG), hint objectives, alias canonicalisation, and legacy alias-tape restore.
- **Status**: Ready to be cataloged as a `featured` unfolding incremental game.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program` at `game/Game.roc:55-65`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program` at `game/Game.roc:55-65`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program` at `game/Game.roc:67-72`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability protocol (`wants`)**: [`game/Game.roc`](game/Game.roc) lines 1460–1461
  unconditionally return `wants = |_m| "{}"` (see [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md));
  note the manifest-vs-code discrepancy that [`app.toml`](app.toml) lines 22–23 declare
  `purity = "pure"` alongside non-empty `permissions = ["graph", "graph.read"]`
  even though all `id.ember-engine-idle/v1:` triples are emitted passively inside
  `records` JSON (`game/Game.roc:1780`, checked at `game/Game.roc:2223`) without
  runtime host requests (53 inline `expect` checks in `game/Game.roc`).

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.

## Manifest Drift Audit

- **Audit timestamp:** `2027-01-01T18:23:27Z` (`2027-01-01T12:23:27-06:00`)
- **Base commit:** `c3437956318d2691962e25240f32fc2e5fdd1e0f`
- **Executor model:** `Gemini` (runtime exposes only the generic model name `Gemini`)
- **Selection seed:** `Gemini|2027-01-01T18:23:27Z|2027-01-01T12:23:27-06:00`
- **Manifest status:** Manifest tension flagged in `EXPOSITION.md` and `PROPOSED_ISSUES.md`: `app.toml:22-23` declares `purity = "pure"` alongside `permissions = ["graph", "graph.read"]`, while `game/Game.roc:1460-1461` unconditionally returns `wants = |_m| "{}"` and emits `id.ember-engine-idle/v1:...` triples passively inside `records` (`graph_records`).
- **Verified manifest fields:** `id = "ember-engine-idle"`, `version = "0.1.0"`, `primary_genre = "incremental"`, `genres = ["incremental", "bbs-door", "strategy"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/ember-engine-idle"`), `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/ember-engine-idle-web.wasm"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`.
- **Static source verification:** 53 inline `expect` declarations in `game/Game.roc`; `wants` at lines `1460-1461` matches `wants = |_m| "{}"`. Not compiled by producer (`compiled_by_producer: false`).
