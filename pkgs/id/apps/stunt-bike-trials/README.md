# Stunt Bike Trials

A deterministic side-view motorbike trials course for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Ride from the start to the
finish flag over rolling terrain without touching the ground with your head.
Throttle drives the rear wheel and lifts the front, so full gas on its own
flips the bike over backwards: lean forward to keep the front wheel down on
climbs, and lean back to stop a nose dive on descents.

## Manifest and capabilities

Declared in `app.toml`:

- `id`: `"stunt-bike-trials"`, `name`: `"Stunt Bike Trials"`, `version`: `"0.1.0"`, `primary_genre`: `"arcade"`, `genres`: `["arcade", "simulation"]`
- `[program]`: `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]`: `mode = "adapter"`, `route = "/stunt-bike-trials"`
- `supported`: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- `default_surface`: `"text"`, `line_mode`: `true`, `wasm_bundle`: `"web/stunt-bike-trials-web.wasm"`
- `purity`: `"impure"`, `permissions`: `["time.tick"]`
- `wants`: wraps `id_raw_wants` with `OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))` (`game/Game.roc:895-905`) and returns `{"v":1,"subscribe":["time.tick:<ms>"],"requests":[]}` (`80` ms on `"hard"`, `100` ms default, `120` ms on `"easy"`) while `running` and `state == riding`, and `"{}"` otherwise.

### Manifest (`app.toml`) Audit

| Field                                     | Declared in `app.toml`                                                                                                | Source & Contract Verification                                                                                                                                                                                             |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `app.id` / `name` / `version`             | `stunt-bike-trials` / `Stunt Bike Trials` / `0.1.0`                                                                   | Matches `app_id` in `records()` ([`game/Game.roc`](game/Game.roc) `L956`, `L988`; `42` inline `expect` checks)                                                                                                             |
| `app.primary_genre` / `genres`            | `arcade` / `["arcade", "simulation"]`                                                                                 | Matches arcade catalog metadata in [`app.toml`](app.toml) (`app.toml:6-7`)                                                                                                                                                 |
| `program.kind` / `source`                 | `roc-world` / `program/`                                                                                              | [`program/main.roc`](program/main.roc) (`L8`) exposes `Game.program` (`game/Game.roc:62-72`)                                                                                                                               |
| `interfaces.web`                          | `mode = "adapter"`, `route = "/stunt-bike-trials"`                                                                    | [`web/main.roc`](web/main.roc) (`L15`) exposes `Game.program`; builds `web/stunt-bike-trials-web.wasm`                                                                                                                     |
| `platforms.supported`                     | 8 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) | [`stdio/main.roc`](stdio/main.roc) (`L8`) exposes `Game.stdio_program` (`game/Game.roc:73-78`); standalone build scripts in `program/`, `web/`, `stdio/`                                                                   |
| `platforms.default_surface` / `line_mode` | `text` / `true`                                                                                                       | Text-first line-oriented command interface in `game/Game.roc`                                                                                                                                                              |
| `platforms.purity` / `permissions`        | `impure` / `["time.tick"]` (`app.toml:22-23`)                                                                         | Matches `wants` (`game/Game.roc:895-905`, via `OptionalCap.filter_wants_caps` wrapping `id_raw_wants`) subscribing to `time.tick:<ms>` (`80`/`100`/`120` by difficulty) while `running` and `state == riding`, else `"{}"` |

## Controls

Inputs are capped at 400 UTF-8 bytes (and may also be JSON host events).

Input is case-insensitive and extra spacing (including tabs) is ignored;
aliases (`w`/`a`/`s`/`d`, `.`, `p`, `r`, `t`, `n`, `?`, bare `1`-`3`, and
friends) land on the same canonical commands. Anything else — unknown words,
extra words, a command that cannot apply right now — changes nothing and
answers with a `NOTICE:` line saying why. The view's `Buttons:` row lists
exactly the commands that apply in the current state, spelled as typed.

- `gas`, `coast` and `brake` set the throttle. Gas only drives while the rear
  wheel touches the ground; brake works while either wheel does.
- `lean back`, `lean forward` and `lean center` rock the frame.
- `step` or `step N` (1 to 1000) advances the ride by ticks; `run` lets the host
  tick it ten times a second (`tick` advances 1 tick while running) and `pause`
  stops that.
- `restart` puts the bike back at the last checkpoint flag after a crash, or at
  any time while riding, and adds a fault. The clock keeps running. After a
  finish or timeout it reruns clean instead of being a dead button.
- `retry` starts a new run from the start of the same course and keeps the best
  run, which then rides along as the ghost `g`.
- `hint` gives one contextual tip, at most three per run, at -150 score each;
  the free `Warning:` line already calls out wheelies, nose dives, low head
  clearance, steep climbs and low time.
- `next` (only after finishing) advances Meadow → Quarry → Ridge, then laps
  back to the Meadow with a tighter clock, a tighter par and a score
  multiplier. `course 1`, `course 2` or `course 3` picks a course directly
  and clears the best run. `reset` reruns the same course and lap, keeping
  the best run and ghost.

The view carries `GOAL:` and `DANGER:` lines, a live score (progress and
checkpoints earn; time, faults and hints cost; finishing pays a par bonus,
multiplied by lap) and a finish grade: Gold for a fault-free run well under
par, Silver under par with at most two faults, otherwise Bronze.

The window follows the bike: `o` are the wheels, `@` is the rider's head (`X`
after a crash), `P` are checkpoint flags, `F` is the finish and `#` is ground.
A run ends when the head touches the ground, when the bike reaches the finish,
or after 600 seconds (6000 ticks).

## Physics

All positions and speeds are integers, 256 sub-units to a cell. The terrain is
piecewise linear between control points eight cells apart, and the seed adds
small bumps to every inner control point, so each seed rides a little
differently. The bike is two wheels held one wheelbase apart. Every tick runs
four sub-steps in a fixed order: gravity, throttle and lift, brake, lean,
movement with a speed limit, the wheelbase constraint, ground contact (which
cancels the speed pushing into the slope and adds a little rolling friction)
and the head check. Integer division truncates toward zero and square roots
are floor square roots, so every host computes the same ride.

## State and records

`records()` (`game/Game.roc:945-995`) emits JSON with 32 top-level keys: `app_id` (`"stunt-bike-trials"`), `seed` (number), `course` (number),
`state` (string), `time` (number), `running` (boolean), `throttle` (string), `lean` (string), `checkpoint` (number), `faults` (number),
`progress` (number), `rear` (`"<x> <y> <vx> <vy>"`), `front` (`"<x> <y> <vx> <vy>"`), `head` (`"<x> <y>"`), `best_time` (number), `best_faults` (number), `ghost` (`"<x> <y>"` or `null`),
`board` (48 by 14 string), `hash` (string), `score` (number), `lap` (number), `grade` (string), `time_left` (number),
`distance_to_finish` (number), `ghost_delta` (number), `warning` (string), `buttons` (string), `next_course` (number),
`notice` (string), `hints` (number), `moves` (number), and `app_result` (`app_id:
"stunt-bike-trials"`, `result_kind: "time_trial"`, `players: ["player"]`,
`outcome: "in_progress" | "finished" | "crashed" | "timeout"`, `summary`). A
finished run that is faster than the best, or as fast with fewer faults,
becomes the new best.

`snapshot()` emits JSON `{"version":3,"seed":...,"history":[...],"time":...,"hash":"..."}`
holding the seed, every accepted command (consecutive steps share one history
entry), the time, and the hash. `restore()` validates all five fields, accepts
versions 1-3 (older histories only use commands that still parse the same way),
bounds the history (at most 20000 short entries) before replaying it from
`init(seed)` — rebuilding the ghost and lap — and falls back to `init(0)` when
any command does not apply or the replayed history, time, or hash disagrees.
`snapshot()` (`game/Game.roc:1038-1039`) wraps `snapshot_body(model)` with
`HistorySave.with_note(..., "notice", model.notice)` so the current notice line
is persisted alongside the replay body, and `restore()` (`L1124`, wrapping `id_raw_restore` at `L1131`) preserves
it via `HistorySave.keep_note(...)`; a rejected command leaves `snapshot_body`
(seed, history, time, and hash) unchanged while updating the persisted `"notice"`.

## Build and test

From the repository root (remote CI is the supported verification path;
`game/Game.roc` defines 42 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc check pkgs/id/apps/stunt-bike-trials/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/stunt-bike-trials/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/stunt-bike-trials/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/stunt-bike-trials/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/stunt-bike-trials/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/stunt-bike-trials/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app stunt-bike-trials
nix develop ./pkgs/id --command bash pkgs/id/apps/stunt-bike-trials/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stunt-bike-trials/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/stunt-bike-trials/program/build.sh
node pkgs/id/apps/stunt-bike-trials/test-web.mjs
```

Build outputs: `program/stunt-bike-trials.wasm`, `web/stunt-bike-trials-web.wasm`,
and `stdio/stunt-bike-trials-stdio`. `test-web.mjs` replays a scripted rider
through every course on four seeds and compares the browser build with an
independent JavaScript port after every command.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program` at `game/Game.roc:62-72`) targeting the Wasm32 8-callback Plaza ABI v1
  (16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters
  `plaza_compiler_dialect_version() -> 1` for `roc-v1` and
  `plaza_state_codec_version() -> 1` for `utf8-text-v1`) specified in
  [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)
  ([capability protocol](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (14 `web_*` exports + `memory`,
  `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Game.stdio_program`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform (built as `x64musl` by `stdio/build.sh`)
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:895-905` wraps `id_raw_wants` with
  `OptionalCap.filter_wants_caps` and returns
  `"{\"v\":1,\"subscribe\":[\"time.tick:<ms>\"],\"requests\":[]}"` (`80`/`100`/`120` ms by difficulty) while
  `model.running and model.state == riding` and `"{}"` otherwise (`time.tick`
  subscription per [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)),
  matching [`app.toml`](app.toml) (`app.toml:22-23`: `purity = "impure"`, `permissions = ["time.tick"]`;
  `Game.program` at `game/Game.roc:62-72`, `Game.stdio_program` at `game/Game.roc:73-78`,
  42 inline `expect` checks; see [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).

## Scheduled CI coverage

- [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) —
  authoritative inventory of scheduled CI workflows and cron cadences (manifest census via
  [`roc_app_census.py`](../../scripts/roc_app_census.py); flat `r3` patch-series handoff follows
  [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)).
- [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) —
  nightly `pkgs/id` workspace checks (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`).
- [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) —
  nightly Roc game app build and contract checks (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`).

### Manifest (`app.toml`) Audit

- **Run:** `20270102-190124z` (`2027-01-02T19:01:24Z` / `2027-01-02T13:01:24-06:00`)
- **Model:** `Gemini (executing runtime exposes only the generic model name Gemini)`
- **Selection seed:** `Gemini|2027-01-02T19:01:24Z|2027-01-02T13:01:24-0600`
- **Base SHA:** `3bd5b71082711b17040eb1b2aa499a0dce45fb8f`
- **Parity:** `id = "stunt-bike-trials"`, `name = "Stunt Bike Trials"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "simulation"]`, `purity = "impure"`, `permissions = ["time.tick"]`, 8 supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `wasm_bundle = "web/stunt-bike-trials-web.wasm"`; verified against `game/Game.roc` (1,477 lines, 42 col-0 `expect` checks at `L1187-1468`, `program` `L62-72`, `stdio_program` `L73-78`, `wants` `L895-905` via `OptionalCap.filter_wants_caps` wrapping `id_raw_wants` emitting `time.tick:<ms>` while riding or `{}`, `records` `L945-995` with `app_id: "stunt-bike-trials"` at `L956,988`), platform entrypoints (`program/main.roc:8`, `web/main.roc:15`, `stdio/main.roc:8`), and build scripts (`program/build.sh:16`, `web/build.sh:16`, `stdio/build.sh:14`).
- **Notes:** Zero semantic or schema drift found between `app.toml` and `game/Game.roc`.
- **Status:** Producer-complete and statically audited (`compiled_by_producer: false`).
