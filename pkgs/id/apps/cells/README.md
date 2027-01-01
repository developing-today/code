# Cells (Conway's Game of Life)

A platform-agnostic Roc cellular-automaton arcade game plus free-play lab
(up to 38x16, 4 rules, 7 classic patterns).

## Challenge mode (default, `init(0)` / `init(1)`)

Six escalating levels, then endless cycles with tighter edit budgets and
slightly higher population targets. Each level has a goal, a generation
limit, and a limited number of seed edits (`toggle`/`seed`/`kill`):

1. **First Flight** — 5x5 glider `[[1,0],[2,1],[0,2],[1,2],[2,2]]`; survive
   to gen 8 with pop >= 5 (the glider translates `(+1, +1)` every 4 gens).
2. **Edge Rescue** — a blinker dying on the dead edge; seed one cell beside
   its top cell and survive to gen 10.
3. **Bloom** — reshape an L-tromino into an r-pentomino; reach pop >= 16.
4. **Broken Pulsar** — restore the pulsar's 3 missing seeds so it settles
   into its period-3 oscillation with pop >= 40.
5. **Gun Club** — Gosper glider gun; seed a corner block/blinker so the
   population peak reaches >= 68 (the gun alone peaks near 65).
6. **Acorn Long Haul** — ride the acorn's eruption and survive to gen 60
   with pop >= 15.

Win by meeting the goal before the limit (multi-step runs stop the moment
the level is decided); lose by extinction, deadline, or freezing into a
still-life with no edits left. Score is live in the view and banks on a win
(base + level + unused edits + time left + population; a loss banks a small
survival credit). `next` advances keeping seed/score, `reset` retries the
level, `hint` explains the level, `help` lists commands. Danger warnings
flag collapsing/overcrowded populations and approaching deadlines.

Commands are case-insensitive, tolerate extra whitespace, and accept
aliases (`s`/`tick`/`go`, `ff`, `n`/`skip`, `r`/`retry`, `tip`, `?`,
`t`/`flip`, cursor `h j k l`/arrows + space). The view declares a button
row `[Step] [Run] [Hint] [Next] [Reset] [Help]`; each label is a command.
Unknown or illegal input is refused with an explanatory notice, never a
silent no-op. JSON commands (`Step`, `Run`, `Next`, `Hint`, `Help`, `Free`,
`Challenge`, plus the lab kinds below) mirror the text commands.

## Free play (sandbox)

`free`/`sandbox`, any lab tool, or `init(seed >= 2)` (24x16 seeded soup)
gives the original lab: resize 5..38 x 5..16 / `lab` (24x16), toroidal
wrap toggle, 4 rules (`life`, `highlife`, `seeds`, `daynight`), 7 pattern
stamps (`glider`, `lwss`, `pulsar`, `pentadecathlon`, `r-pentomino`,
`acorn`, `gosper-gun`), seeded soup, multi-step fast-forward, cursor
editing (cursor shown as `+`/`@`), and periodicity/extinction detection.
Using a lab tool during a challenge ends that run and switches to free
play (announced in the view); `challenge` returns to the current level.
Graph.plan pattern export, RunGraph, and `auto_saved` persistence are
preserved; records carry mode/level/status/score/edits/goal additively.

- Pure game logic: `game/Game.roc` (`54` inline `expect` tests, including
  play-to-completion wins for all six levels, a loss + retry, edit-budget
  refusal, and legacy-snapshot restore; `wants = |_model| "{}"`)
- Snapshots: lossless v2 with additive game fields; legacy v1 and
  pre-game v2 snapshots restore as free play
- `roc-world` target: `program/main.roc` (`bash program/build.sh` → `program/cells.wasm`)
- `roc-web-wasm` target: `web/main.roc` (`bash web/build.sh` → `web/cells-web.wasm`)
- `roc-stdio` line target: `stdio/main.roc` (`bash stdio/build.sh` → `stdio/cells-stdio`)
- Additional declared `app.toml` host targets (via line/semantic adapters): `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`

## Manifest & Platforms

Declared in [`app.toml`](app.toml) and implemented in [`game/Game.roc`](game/Game.roc):

- **Identity & metadata:** `id = "cells"`, `name = "Cells"`, `version = "0.1.0"`, `primary_genre = "simulation"`, `genres = ["simulation", "sandbox"]`
- **Program entrypoint:** `[program]` `kind = "roc-world"`, `source = "program/"`
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/cells"`, `wasm_bundle = "web/cells-web.wasm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & I/O:** `default_surface = "screen"`, `line_mode = true`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc:1303-1304` sets `wants = |_model| "{}"`)

### Manifest (`app.toml`) Audit

Line-by-line audit of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (1,723 lines, 54 col-0 `expect` checks at `L1538–1723`, `program` `L67–77`, `wants` `L1303–1304`, `records` `L1255–1256`, `app_id` `L1230,1242,1290`), platform entrypoints (`program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:10–30` wrapping `Game.program`), and standalone build scripts, re-verified on `2027-01-01T22:21:18Z` (`2027-01-01T16:21:18-06:00`, `base_sha` `5f1febf7a4`, producer `Gemini`, seed `Gemini|2027-01-01T22:21:18Z`; 0 manifest/source drift):

| Field                                       | Declared value                                                                                            | Verified source                                                                                                                                         |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `cells` / `Cells` / `0.1.0`                                                                               | `app.toml:2-4`, `game/Game.roc:1230`, `game/Game.roc:1242`, `game/Game.roc:1290` (`app_id: "cells"`)                                                    |
| `[app].description`                         | Conway's Game of Life (B3/S23 Moore-8 dead-exterior) cellular automaton.                                  | `app.toml:5`                                                                                                                                            |
| `[app].primary_genre` / `genres`            | `simulation` / `["simulation", "sandbox"]`                                                                | `app.toml:6-7`                                                                                                                                          |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                  | `app.toml:10-11`, [`program/main.roc`](program/main.roc) (`Game.program`, `game/Game.roc:67-77`), [`program/build.sh`](program/build.sh) (`cells.wasm`) |
| `[interfaces.web].mode` / `route`           | `adapter` / `/cells`                                                                                      | `app.toml:14-15`, [`web/main.roc`](web/main.roc) (`Game.program`)                                                                                       |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `app.toml:18` (8 platforms)                                                                                                                             |
| `[platforms].default_surface` / `line_mode` | `screen` / `true`                                                                                         | `app.toml:19-20`, [`stdio/main.roc`](stdio/main.roc) (`program = { init, update, view }`), [`stdio/build.sh`](stdio/build.sh) (`cells-stdio`)           |
| `[platforms].wasm_bundle`                   | `web/cells-web.wasm`                                                                                      | `app.toml:21`, [`web/build.sh`](web/build.sh) (`--output=cells-web.wasm`)                                                                               |
| `[platforms].purity` / `permissions`        | `pure` / `[]`                                                                                             | `app.toml:22-23`, `wants = \|_model\| "{}"` at `game/Game.roc:1303-1304` (`54` inline `expect` checks)                                                  |

Run unit tests, type checks, and host builds from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/cells/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cells/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/cells/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cells/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cells/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/cells/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cells/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cells/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cells/stdio/build.sh
python3 pkgs/id/scripts/roc_app_census.py --check --app cells
```

## app_result & Records Schema

`records(model)` (`game/Game.roc:1255-1301`) emits a JSON object with 25 top-level keys: `generation`, `live` (array of `[x, y]` pairs), `width`, `height`, `outcome`, `run_schema` (`"id.run/v1"`), `seed`, `toroidal`, `rule`, `population`, `peak_population`, `births`, `deaths`, `dynamics`, `mode`, `level`, `status`, `score`, `edits_left`, `goal`, `persistence_hint` (`"auto_saved"`), `autosave_milestone` (`bool`), `state_hash`, `graph_proposal`, and nested `app_result`.

The nested `app_result` object (`game/Game.roc:1288-1298`) carries:

| Field                  | Type / Value                                                                                  | Source               |
| ---------------------- | --------------------------------------------------------------------------------------------- | -------------------- |
| `app_id`               | `"cells"`                                                                                     | `game/Game.roc:1290` |
| `result_kind`          | `"completion"`                                                                                | `game/Game.roc:1291` |
| `players`              | `["observer"]`                                                                                | `game/Game.roc:1292` |
| `score`                | `U64` (`live_score(model)`)                                                                   | `game/Game.roc:1293` |
| `outcome`              | `Str` (`model.status`)                                                                        | `game/Game.roc:1294` |
| `leaderboard_eligible` | `true`                                                                                        | `game/Game.roc:1295` |
| `summary`              | `Str` (`"Cells Lv<level> <status> gen <generation> (<pop> live, <dynamics>, score <score>)"`) | `game/Game.roc:1296` |

`snapshot(model)` (`game/Game.roc:1308-1335`) encodes lossless `v2` JSON (`v`, `width`, `height`, `generation`, `seed`, `toroidal`, `rule`, `cursor_x`, `cursor_y`, `peak_population`, `births`, `deaths`, `recent_hashes`, `dynamics`, `cells`, `outcome`, `mode`, `level`, `status`, `score`, `edits_left`, `notice`, `help`); `restore(text)` (`game/Game.roc:1337-1390`) enforces a 65,536-byte cap and restores both `v2` and legacy `v1` snapshots (restoring legacy snapshots as free play).

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program` at `game/Game.roc:67-77`) targeting the Wasm32 8-callback Plaza ABI v1 (16 `plaza_*` exports plus `memory`, including `plaza_abi_version() -> 1` and paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program` at `game/Game.roc:67-77`) targeting the Web Wasm ABI v1 (14 `web_*` exports plus `memory`, with `web_abi_version() -> 1`, 12 required and 2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`{ init, update, view }` delegating to `Game.program`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform (built as `x64musl` by `stdio/build.sh`)
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & Wants (`WANTS_PROTOCOL.md`)**: `game/Game.roc:67-77` exports the
  8-field `program` record (`init`, `update`, `view`, `layout`, `records`,
  `wants`, `snapshot`, `restore`) with `wants = |_model| "{}"` at `game/Game.roc:1303-1304`,
  matching `purity = "pure"` and `permissions = []` in `app.toml:22-23` per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)
  (verified by 54 inline `expect` tests in `game/Game.roc`).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) — authoritative inventory of scheduled CI workflows and cron cadences.
- [ID CI Check Workflow](../../../../.github/workflows/id-check.yml) — nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [ID Roc Game Workflow](../../../../.github/workflows/id-roc-game.yml) — nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).
- [Patch Series Exchange Contract](../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification protocol.
