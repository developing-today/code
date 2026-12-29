# Rhythm Lanes

A four-lane rhythm game for `id`. **GOAL: clear the chart** — notes fall down four lanes toward a line, and you tap the lane as each note reaches it: `d`, `f`, `j` and `k` (or `1` to `4`, or `tap`/`hit`/`lane` plus a number or key). Keep your **groove** above 0 and finish at 50% accuracy or better to win; empty groove stops the song as a loss on the spot, and finishing under 50% also loses.

The panel declares its controls as a state-aware button row, and every label works verbatim (the text box and the Quake terminal drive the same commands). While the song plays:

```
Buttons: [D] [F] [J] [K] [Tick] [Step 8] [Hint] [Help] [Reset] [Rematch] [Next]
```

Once it ends, win or lose, the dead lane/clock/hint buttons drop away:

```
Buttons: [Rematch] [Next] [Help]
```

Commands are case-insensitive word aliases, normalized (trimmed, lowercased, single-spaced) before anything records them, so `D`, `Tap 1` and `d` are the same canonical command and a word like `Dance` is refused whole — never decomposed into lane keys. Unknown or invalid input (including `step 0`, `step 1001` or `seed x`) shows a visible `ERROR:` line, changes nothing and spends no tick; stray taps, misses and restarts show a `NOTICE:` for the command that caused them. `help` lists the commands; `hint` names the next note's lane and timing for 25 points and no tick, and is refused with an `ERROR:` when the score cannot pay it, so it is never a free oracle and cannot stall or farm the song.

The chart comes from the seed. After a four-beat lead-in, each of 48 beats, 8 ticks apart, holds a note in one of the four lanes or a rest, so a chart has about 32 notes. The song escalates in thirds: the host tick period quickens from 50 ms to 42 ms to 35 ms (`wants` subscribes to `time.tick:50`/`42`/`35` while play is in progress and clears the subscription when the song ends, win or lose), a miss drains more groove (12, then 16, then 20), and the good window tightens from three ticks to two in the final third. `tick`/`wait` and `step N` (1 to 1000; bare `step` is 8) move the clock without a host. Taps and ticks after the song ends are refused with a notice; `reset`/`restart`/`retry`/`rematch`/`again` replay the same seed, `next`/`new` move to seed+1, and `seed N` picks a chart that reset then preserves.

Judging uses the tick count only:

- **Perfect:** within one tick of the beat, 300 points, +4 groove.
- **Good:** within the good window (three ticks, two in the final third), 100 points, +2 groove, reported as **early** or **late** so you can correct your timing.
- **Stray:** tapping a lane with no note due breaks your combo and costs 100 points, so mashing every lane nets about nothing.
- **Miss:** a note past its window. A miss resets the combo and drains groove by section (above); groove starts at 100 and caps there. The panel warns as groove falls and shows **DANGER** at 30 or below.
- **Combo:** each hit in a row adds a tenth to the points of the next, up to four times.

At the end the panel shows WIN or LOSE with a grade from accuracy, where a perfect counts 3, a good 1 and a miss 0: S from 95 percent, A from 85, B from 70, C from 50, D from 35, F below. Clearing needs the C bar (50%) with groove left, so an all-good run (33%, grade F) loses despite never missing. The tally also shows notes left, live accuracy and the current section (1/3 to 3/3) while you play.

The same seed and the same taps on the same ticks always give the same score, because nothing reads the wall clock. A snapshot holds the seed, the clock, the score and combo, and one judgement per note; the chart is rebuilt from the seed and groove/win/lose are derived from the judgements, so the legacy `rhythm-lanes v1` snapshot format is unchanged and old snapshots still restore. A snapshot that play could not reach restores a new game: a note well past the line left unjudged, a hit recorded before its window opened, a score above what the judgements could have earned in order, or a combo/best longer than the hit runs in the marks. The checkpoint marker lines for the last outcome/judgement are likewise validated against the restored song. Seeds run to the full unsigned 64-bit range; `next` wraps the largest seed back to 0.

Records are JSON with the tick, score, combo, best combo, counts of each judgement, notes remaining, accuracy, grade, groove, seed and state (`in_progress`/`won`/`failed`), plus an `app_result` block of kind `score` whose outcome is `grade_<letter>` on a clear, `failed` on a loss and `in_progress` otherwise. `test-web.mjs` plays random tap scripts at three skill levels on four seeds and checks every tick against an independent JavaScript model; that model needs the stray cost, groove/win/lose, tightened final window, tempo steps, hint payment gate, F grade, state-aware buttons and snapshot reachability checks above before it will agree again.

The web adapter plays no sound. A beat-clock audio cue in `id-live` that follows the tick index would let a page play the chart in time; it is not part of this app.

## Manifest, build, and test (`app.toml`)

- **App & Program:** `id = "rhythm-lanes"` (`name = "Rhythm Lanes"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`), `[program]` (`kind = "roc-world"`, `source = "program/"`).
- **Route & bundle:** `[interfaces.web]` serves `/rhythm-lanes` (`mode = "adapter"`)
  using `wasm_bundle = "web/rhythm-lanes-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`,
  with `default_surface = "text"` and `line_mode = false`.
- **Capabilities:** `purity = "impure"`, `permissions = ["time.tick"]` (`app.toml:22-23`; `wants` at `game/Game.roc:534-535` subscribes to `time.tick:<tempo_ms>` while active and returns `"{}"` once finished).
- **Build scripts:** `program/build.sh` (`roc-world`), `web/build.sh` (`roc-web-wasm`),
  and `stdio/build.sh` (`roc-stdio`).

From the repository root, through Fleet:

```sh
# Run the 113 inline `expect` tests in game/Game.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/rhythm-lanes/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/rhythm-lanes/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/rhythm-lanes/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/rhythm-lanes/stdio/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/rhythm-lanes/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rhythm-lanes/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/rhythm-lanes/stdio/build.sh
nix develop ./pkgs/id --command node pkgs/id/apps/rhythm-lanes/test-web.mjs
python3 -I pkgs/id/scripts/roc_app_census.py --check --app rhythm-lanes
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program` at `game/Game.roc:54-64`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program` at `game/Game.roc:54-64`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio_status(Game.program, "rhythm-lanes", summary, status)` via `id-midway-kit`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Wants & capability parity**: `game/Game.roc:534-535` returns `"{}"` when
  `over(model)` and `"{\"v\":1,\"subscribe\":[\"time.tick:${tempo_ms(model).to_str()}\"],\"requests\":[]}"`
  while playing (dynamic `time.tick` subscription per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`../../examples/roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)),
  matching `app.toml:22-23` (`purity = "impure"`, `permissions = ["time.tick"]`;
  `Game.program` at `game/Game.roc:54-64`, 113 inline `expect` checks).

## Fleet Schedule & CI Governance

- **Fleet schedule registry**: [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and recurring fleet cadences.
- **ID CI check workflow**: [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) — repository CI workflow covering `pkgs/id` checks.
- **ID Roc game CI workflow**: [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) — repository CI workflow covering `pkgs/id/apps/*` Roc game checks.
- **Patch-series exchange contract**: [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) — flat `r3` handoff rules for producer patch series.
