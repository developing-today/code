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
- **Purity & Permissions**: `purity = "pure"`, `permissions = ["graph", "graph.read"]` (note: `game/Game.roc` emits `wants = |_m| "{}"` with pure `graph_records` exported in `records`)

## Multi-Host Fit

Pure, zero-I/O, escape-free (`0x1B`-free, <= 78 cols) line-mode design supporting all 8 platforms:

`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

- `program/main.roc` — `roc-world` platform entrypoint (`Game.program`).
- `web/main.roc` + `web/build.sh` — `roc-web-wasm` browser bundle entrypoint (`Game.program`).
- `stdio/main.roc` — `roc-stdio` line-oriented native host entrypoint (`Game.stdio_program`, with `"records"` toggle for raw JSON export).

## Unfolding Phases

1. **Phase I — Hearth**: Begin with a dim ember in the ash (`warmth 20/100`). Stoke the hearth (`stoke` / `s`, banking embers), gather ore, wood, and scrap (`gather` / `g`), split fuel (`fuel` / `f`, +1 warmth), and keep warmth above 0. A cold hearth stops idle work and relights only by spending embers (`5 + prestige`, capped at 10); cold with too few embers **loses the run** (grade F, `outcome: "lost"`) — `reset`/`seed` restart eased (relief +1, cap 3: +10 warmth/+5 embers per level, −50 score per loss) with prestige/victories/hint debt kept. A cold hearth stops **all** active work (build/craft/trade/assign included), not just idle production; only `stoke`, `hint`, `next`, `quit`, inspection, `reset`, and `seed` still work. Gather 6 ore and 4 wood to build the kiln (`build kiln`).
2. **Phase II — Workshop & Gatherers**: Building the kiln attracts 2 wandering survivors and unfolds automated production: `build bellows` (2x smelting rate), `build trap` (passive `SCR`), `build hut` (+2 workers, up to 3 huts), `build smelter` (auto-refines `IRN` & buffers warmth), `build forge`, worker assignment (`assign <gather|fuel|smith|scout|idle> [n]`), `craft iron|glass|coil`, and `salvage [n]`.
3. **Phase III — Expeditions**: Unlocks when you build the forge or hit the 20 lifetime ingot milestone (`Engine.milestone`). Dispatch seeded scouting trips (`scout short`, `scout deep`) using deterministic xorshift64 RNG for relics (`REL`), glass (`GLS`), coils (`COL`), and scrap (`SCR`), balancing heat risk against reward. Trade at `trade relic` or `trade iron`.
4. **Phase IV — Signal Beacon**: Unlocks after 2 expeditions (or holding 2 `REL` + 1 `COL`). Escrow all three Beacon assemblies into the conserved `beacon` ledger account (`beacon frame`, `beacon lens`, `beacon core`), then `ignite` at `warmth >= 40 + 5*prestige` (capped at 60) and `fuel >= 2` to win (`outcome: "won"`, `beacon_lit: true`, with grade/score/ticks feedback). Continue endlessly or run `next` (alias `prestige` / `p`) for a harder prestige run (resetting a won run escalates the same way instead of replay-farming the identical board for victories): warmth/gather bonuses, but colder ash chills each gather (up to +3) and `advance`, relight costs more embers, ignition needs more warmth, and the expedition RNG is offset so the same seed scouts differently.

Every non-`records` view (main and inspection panels) shows labelled `SCORE: … GRADE: … HINT-DEBT: …/20`, `GOAL: …` (current objective with have/need counts), and `DANGER: …` (`DANGER: none` when safe; `! DANGER: …` for low/cold warmth, ember shortage, fuel starvation, lost/quit runs) lines. Grades are `-`/D (100)/C (550)/B (1100)/A (1800)/S (2400) from this run's score, F on a lost or quit-forfeited run.

The declared button row is state-aware verbatim plain commands, e.g. `Buttons: gather | hint | reset | help` at start and `Buttons: build kiln | gather | stoke | fuel | hint | reset | trade iron | help` when the kiln is affordable — exactly what host default-controls decks, text boxes, and Quake-style terminals should send. Unaffordable, capped, locked, cold-blocked, and otherwise dead actions are omitted (cold: only `stoke`/`hint`/`reset`/`help`; lost/quit: only `reset`/`hint`/`help`, plus `next` after a lit quit). Bracketed/capitalised labels (`[Build Kiln]`, `[Gather]`) and word aliases (`s`, `collect`, `inv`, `wait`, `b kiln`, `restart`, …) are still accepted as input and canonicalised before dispatch and command-log recording, so every surface/spelling replays as one canonical tape entry. Junk, wrong-arity, unknown-argument, and out-of-range input is an `ERROR:` with zero state change (notice only; inspection view and tape untouched).

`hint` names the exact next objective but costs assist debt: +1 hint debt per hint (cap 20, −25 score each, shown in the view/records). Debt survives `reset`/`restart`, `quit`, `seed`, prestige, and snapshot/restore, so it cannot be laundered. `quit` forfeits the run (grade F unless the Beacon is lit); only inspection, `hint`, `next`, `reset`, and `seed` work afterwards.

## Controls

| Command                                                   | Effect                                                       |
| --------------------------------------------------------- | ------------------------------------------------------------ |
| `stoke` / `s`                                             | Burn 1 wood/fuel to warm the hearth and bank embers; cold ash relights to 10 warmth for `5+prestige` embers (too few = run lost) |
| `gather` / `g`                                            | `Engine.gather`: +3 ore, +2 wood, +SCR (chills warmth)       |
| `fuel` / `f`                                              | `Engine.fuel`: 1 wood -> +4 fuel & +1 warmth (refused when cold) |
| `advance [1..60]` / `wait` / `w` / `tick` / `t`           | Step kiln smelting, traps, workers, smelters, and cooling (stopped when cold; buffers slow cooling, never heat) |
| `build kiln\|bellows\|trap\|hut\|smelter\|forge`          | Construct workshop upgrades                                  |
| `assign <gather\|fuel\|smith\|scout\|idle> [1..8]`        | Assign or reset workshop workers                             |
| `craft iron\|glass\|coil`                                 | Refine `IRN`, blow `GLS`, wind `COL`                         |
| `salvage [n]`                                             | Convert 1..20 available ingots into +3 `SCR` each            |
| `scout [short\|deep]`                                     | Seeded expedition for `REL`, `GLS`, `COL`, and `SCR`         |
| `trade relic\|iron`                                       | `1 REL -> 4 SCR + 1 GLS` or `4 SCR -> 1 IRN`                 |
| `beacon frame\|lens\|core`                                | Escrow Signal Beacon assemblies into `beacon` account        |
| `ignite`                                                  | Ignite the assembled Signal Beacon (warmth >= 40+5*prestige, fuel >= 2) |
| `next` / `n` / `prestige`                                 | After victory: harder prestige run (warmth & gather bonuses, colder ash); before victory, names the remaining goal |
| `hint` / `h`                                              | Name the exact next objective command (+1 hint debt, cap 20, −25 score; debt survives reset/quit/seed/restore) |
| `seed <n>`                                                | Fresh deterministic seed `n mod 1_000_000` (prestige cleared; hint debt/relief/losses kept) |
| `quit`                                                    | Forfeit the run (grade F unless Beacon lit; hint debt kept)  |
| `ledger` / `inv` / `beacon` / `graph` / `legend` / `help` | Toggle inspection panels                                     |
| `records`                                                 | Toggle raw JSON export (same toggling/taped path on stdio, text, terminal) |
| `reset` / `restart`                                       | Restart: loss eases (relief +1), win escalates (prestige +1), hint debt/victories kept |

## Export & Save Schemas

### `records` JSON

Single valid JSON line containing:

- `app_id`: `"ember-engine-idle"`
- `seed`, `phase`, `phase_name`, `warmth`, `max_warmth`, `embers`, `ore`, `wood`, `fuel`, `ingots`, `total_ingots`, `ticks`
- `scrap`, `iron`, `glass`, `coils`, `relics`
- `workers_total`, `traps`, `huts`, `smelters`, `forges`, `kiln`, `bellows`, `expeditions`
- `beacon_frame`, `beacon_lens`, `beacon_core`, `beacon_lit`, `prestige`, `victory_count`, `score`, `grade`, `lost`, `hint_debt`, `relief`, `losses`, `ended`, `relight_cost`
- `conserved`: boolean from `Currency.conserved(m.bank)`
- `engine_snapshot`: inner `id-ember-engine` `EE1:...` token
- `graph_records`: `id.ember-engine-idle/v1:...` triples for hearth state, milestones (`kiln`, `bellows`, `twenty_ingots`, `forge`, `expedition`, `beacon_lit`), and resource balances
- `app_result`: standard completion block (`result_kind: "completion"`, `players: ["p1"]`, `score`, `outcome`, `summary`)

### Canonical Snapshot / Restore

`snapshot` emits `EE1:<seed>:<command_count>:<semicolon_separated_commands>` with canonical command spellings (aliases/button labels are canonicalised before recording); fresh/legacy snapshots are byte-identical. `reset` appends to the existing tape so replay reconstructs carry-over (prestige, hint debt, relief, losses); a full-tape (2000-command) reset starts a fresh log and moves prestige/victories into an `EE2:<seed>:<base_prestige>:<base_victory>:<count>:<tape>` header, or — when hint debt/relief/losses must also survive a cleared tape (full-tape reset or `seed`) — an `EE3:<seed>:<base_prestige>:<base_victory>:<base_hint_debt>:<base_relief>:<base_losses>:<count>:<tape>` header.
`restore` validates the `EE1`/`EE2`/`EE3` header, canonical decimal `seed` (`< 1000000`), tight header bounds (prestige/victory ≤ 100, hint debt ≤ 20, relief ≤ 3, losses ≤ 20), `command_count`, and per-command length, replays every command from the header base, and checks the replayed snapshot against the canonicalised tape — so legacy EE1/EE2 tapes recorded with aliases (`s`, `g`, `inv`, `wait`, `b kiln`) still restore exactly, while tampered headers, non-canonical EE3, and junk tapes (junk is an unrecorded `ERROR`, so its replay log is shorter) fall back cleanly to `init(0)`.

## Verification

```bash
export PATH="/home/antigravity/.local/bin:$PATH"
roc test pkgs/id/apps/ember-engine-idle/game/main.roc
roc check pkgs/id/apps/ember-engine-idle/program/main.roc
roc check pkgs/id/apps/ember-engine-idle/web/main.roc
roc check pkgs/id/apps/ember-engine-idle/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app ember-engine-idle
```

- **Tests**: 61 authored `expect` blocks in `game/Game.roc`, including a full win (grade/score feedback) and a full lose (cold hearth, ember reserve drained, grade F, eased reset recovery), state-aware verbatim `Buttons:` rows with no dead labels, labelled GOAL/DANGER/SCORE/GRADE in every view, junk/arity `ERROR` zero-change, hint debt surviving reset/quit/seed/prestige/restore (capped, score-priced), loss relief vs win-reset prestige escalation, cold-hearth stop of all active work, no-free-heating regressions, EE2/EE3 snapshot restore with forgery bounds, prestige escalation (hotter ignite, pricier relight, offset scout RNG), hint objectives, alias canonicalisation, and legacy alias-tape restore.
- **Status**: Ready to be cataloged as a `featured` unfolding incremental game.
