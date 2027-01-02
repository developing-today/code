# Paper Comet

Guide a folded paper swallow across dusk mountain passes by balancing **wing folds**, **fuel regeneration**, **powered boosts**, and **wind currents**.

**Goal:** reach the `>` gate on every pass. Each pass starts frozen on the perch; your first move launches an **auto-glide clock** that drifts you one column east per beat unless you steer, and the clock tightens every pass (see Platforms). Win all passes to unlock the next seeded course; crash and you retry the same course against your ghost trace, with **relief** slowing the clock (+50 ms per crash retry, capped at +150 ms; winning on to the next course resets relief and tightens the clock).

- **Seed 0 (Classic Dusk):** 3 passes with the classic line intact plus wind currents, downdrafts, and tailwinds guarding alternate lanes.
- **Seed 1+ (Seeded Courses):** 4 procedurally generated gate courses with deterministic ridges, thermals, wind bands, and shifting gate altitudes. Winning a course and pressing **Next** advances to seed + 1 (best score/medal and attempt count carry over; the winning tape becomes the ghost, re-flown on the new course).

## Controls

Every action advances one column east (`x + 1`):

| Key | Action              | Cost      | Trajectory | Fuel Δ          | Effect                                                           |
| --- | ------------------- | --------- | ---------- | --------------- | ---------------------------------------------------------------- |
| `d` | Glide (Drift)       | free      | `y + 1`    | `+12` (cap 100) | Gentle descent; recharges boost reserve                          |
| `s` | Dive (Steep Drift)  | free      | `y + 2`    | `+22` (cap 100) | Fast drop into thermals/stars; big fuel regen                    |
| `w` | Fold (Climb)        | `1` fold  | `y - 1`    | `0`             | Climbs over ridges (ignored at `0` folds)                        |
| `b` | Boost (Pierce)      | `25` fuel | `y`        | `-25`           | Level burn; **pierces** headwinds `<` and downdrafts `v`         |
| `e` | Flare (Power Climb) | `35` fuel | `y - 1`    | `-35`           | Emergency climb without spending a fold; **pierces** `<` and `v` |

Use `reset` to start a new attempt on the same seed (preserving banked best score/medal and recording the prior attempt as a ghost trace). Aborting a live run costs **10 debt**; retrying after a crash/win is free. Best score/medal bank **only on a win** — partial, crashed, or aborted runs bank nothing. In the terminal, `tick` advances one passive glide beat once airborne (`x > 0`).

The view declares a **state-aware** button row with exact accepted tokens only — e.g. `Buttons: [w] [d] [s] [b] [e] [hint] [pause] [enter]` on the perch, `Buttons: [next] [reset] [enter]` after a win/crash, `Buttons: [resume] [reset]` while paused. Unaffordable moves, capped hint/undo, and dead commands (such as `next` mid-run) are not shown. Button labels, plain words, capitals, and arrows still canonicalise to the tape tokens, so tapes/replays/snapshots only ever store `w`/`d`/`s`/`b`/`e`. Any junk or currently-illegal command is a loud `ERROR ...` line with zero state change (the next legal command clears it); only the host clock beat is silent while frozen/paused/over.

The view also shows a `GOAL` line (gate row, columns left, clock state/rate), a live `SCORE` breakdown with medal pace (gold/silver/bronze pace drops permanently when burn or turbulence crosses a threshold), and a warning line: `DANGER` when no move is safe or the clock's auto-glide crashes on the next beat, `CAUTION` with the count of crashing vs safe moves, `CLOSE` within 2 columns of the gate, plus `LOW` when out of folds with fuel below flare cost, and `WIN`/`CRASH` end states with the `[next]`/`[reset]` options. A `HINT locked` line shows the reveal cost/cap; only after paying does it name the best-scoring safe move (goal/star/perch/pierce/thermal/tailwind landings outrank plain flight; fold/fuel costs break ties), or `WARN` when gliding would crash next or no safe move exists. A `GRADE` line shows medal pace plus hints/undos/relief/attempt. Debt (hint/undo/abort) persists across reset/next and snapshots, is subtracted from score, and any hint/undo in an attempt caps its medal at bronze.

## Course Symbols

- `@` / `X`: Swallow (alive / crashed)
- `#`: Cliff wall (ends the run on landing)
- `>`: Pass exit gate flag (advances stage or completes the run)
- `^`: **Thermal updraft** (lifts 2 rows immediately on entry)
- `v`: **Downdraft shear** (drops 1 row on entry unless pierced with `b` / `e`)
- `<`: **Headwind current** (deflects down 1 row and drains `10` fuel unless pierced with `b` / `e`; piercing awards `+15` pts)
- `~`: **Tailwind ribbon** (`+15` fuel bonus and `+5` flow pts)
- `=`: **Perch** (restores `1` wing fold on landing)
- `*`: **Star** (`+10` pts)
- `:`: Live 3-step glide trajectory preview
- `+`: Ghost trace from your previous attempt on the current pass

## Scoring & Par Medals

- **Score:** `100 × passes + 10 × stars + folds + 15 × pierced + 5 × tailwinds + (fuel // 5 on win) + medal_bonus − debt` (floored at 0)
- **Par targets:** `par_moves = stages × 12`, `par_fuel = stages × 20` (fuel spent by boosts and unpierced headwind drag)
- **Medals (on completion):**
  - **Bronze (`B`, +0):** Clear all stages (also the cap for any attempt that used a hint or undo)
  - **Silver (`S`, +25):** Clear within `par_moves`, `fuel_spent <= par_fuel + 25`, `turbulence <= 1`
  - **Gold (`G`, +60):** Clear within `par_moves`, `fuel_spent <= par_fuel`, `turbulence == 0`, and `stars >= stages`

## Trajectory Preview, Trace Recording & Snapshots

- `view` renders the `GOAL` and live `SCORE`-breakdown/medal-pace lines, the 13×9 course, ASCII fuel bar, wind label, live 3-step glide preview (`:`), last-run ghost overlay (`+`), a 1-step `NEXT` lookahead strip for all 5 actions (`W`, `D`, `S`, `B`, `E`), the danger/close warning line, the locked/paid `HINT`/`WARN` line, any `ERROR` line, and the state-aware button row.
- `layout(m, w, h)` expands with a stage ribbon, medal par thresholds, and trace summary when `w >= 68`.
- `records` ([`game/Game.roc`](game/Game.roc) L1165–L1166, wrapping `id_raw_records` at L1222 with `Cohort.inject_fields_json`) emits a 30-key top-level JSON object: `passes`, `folds`, `stars`, `perches`, `seed`, `stages`, `paused`, `moves`, `par_moves`, `fuel`, `fuel_spent`, `par_fuel`, `boosts`, `drifts`, `pierced`, `tailwinds`, `turbulence`, `medal`, `best_score`, `best_medal`, `attempt`, `debt`, `hints`, `undos`, `relief`, `tape`, `last_tape`, `trace`, `last_trace` (arrays of `{"p","x","y","k"}` coordinates for multi-replay overlay), and `app_result` (6-key nested object: `app_id`: `"paper-comet"`, `result_kind`: `"completion"`, `players`: `["pilot"]`, `outcome`: `"won"` | `"lost"` | `"in_progress"`, `score`, `summary`).
- `snapshot` ([`game/Game.roc`](game/Game.roc) L1251–L1252) / `restore` ([`game/Game.roc`](game/Game.roc) L1452–L1453) use the canonical bounded format:
  `PC3|<seed>|<best_score>|<best_medal>|<attempt>|<last_tape>|<tape>|<debt>|<hints>|<undos>|<relief>|<flags>`
  (`flags` is `-`, `P` paused, `H` hint shown, or `PH`). Rejects unsupported versions, invalid bytes, out-of-range fields (seed ≤ 999999, best/debt ≤ 2000, attempt ≤ 9999, hints/undos ≤ 3, relief ≤ 3, debt at least the current attempt's hint/undo charges), non-canonical moves, and forged stats by returning `init(0)`; attempt-1 best must be exact (0, or the win score). Legacy `PC2|<seed>|<best_score>|<best_medal>|<attempt>|<last_tape>|<tape>[|P]` saves still restore (debt/assists/relief 0; the legacy live-maximum best is validated, then attempt-1 best follows the win-only banking rule). One deliberate relaxation: the ghost (`last_tape`) is re-flown on the saved seed and may end early there — that is exactly the state after **Next**, where the winning tape from the prior course becomes the ghost on new terrain — so a truncated ghost replay is accepted (ghost only; the current tape is still canonical-checked).

## Platforms & Capabilities

`app.toml` declares the runtime contract for `paper-comet` (`name = "Paper Comet"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"` with `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/paper-comet"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/paper-comet-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`, `L152-162`) and wraps `id_raw_wants` (`L1228-1229`) with `OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))` (`L1225-1226`), calling `RocCap.beat_subscription(m.x > 0 and !over(m) and !m.paused, beat_ms(m))`, subscribing to `time.tick` only while airborne (`m.x > 0`), unpaused (`!m.paused`), and before the run ends — the clock is frozen on each pass's perch until the first move, then auto-glides (`d`) per beat. `beat_ms` tightens with progress: `max(750 - (pass - 1) × 100 - min(seed, 4) × 25, 400)` ms (seed 0: 750/650/550 across its 3 passes; seed 1's last pass: 425), replacing the old flat 650 ms. Crash relief adds 50 ms per retry (max +150 ms) on top.
- **Living specifications:** conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) (`time.tick` subscription matching `purity = "impure"` and `permissions = ["time.tick"]`); `program/build.sh`, `web/build.sh`, and `stdio/build.sh` delegate to `pkgs/id/scripts/build-midway.sh`.

Test and build each target from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
# Type-check and run the 143 inline `expect` tests in game/Game.roc (1,801 lines, L1491-1785)
nix develop ./pkgs/id --command roc check pkgs/id/apps/paper-comet/game/Game.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/paper-comet/game/main.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/paper-comet/game/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/paper-comet/program/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/paper-comet/web/main.roc
nix develop ./pkgs/id --command roc check pkgs/id/apps/paper-comet/stdio/main.roc
python3 -I pkgs/id/scripts/roc_app_census.py --check --app paper-comet
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-comet/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-comet/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/paper-comet/stdio/build.sh
```

### Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-02T19:01:24Z` (`2027-01-02T13:01:24-06:00`, `origin/main` `3bd5b7108271`, model `Gemini (executing runtime exposes only the generic model name Gemini)`, seed `Gemini|2027-01-02T19:01:24Z|2027-01-02T13:01:24-0600`) against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc) (1,801 lines, 143 col-0 `expect` checks at `L1491-1785`), platform entrypoints, and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) (0 manifest/source drift; `compiled_by_producer: false`):

| Field                                   | Declared value                                                                                                                                       | Verified source                                                                                                                                                             |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`         | `paper-comet` / `Paper Comet` / `0.1.0`                                                                                                              | `app.toml:2-4`, `game/Game.roc:1165-1166`, `L1222` (`app_id: "paper-comet"`, `result_kind: "completion"`, `players: ["pilot"]`)                                             |
| `[app].primary_genre` / `genres`        | `arcade` / `["arcade", "action"]`                                                                                                                    | `app.toml:6-7`                                                                                                                                                              |
| `[program].kind` / `source`             | `roc-world` / `program/`                                                                                                                             | `app.toml:10-11`, [`program/main.roc`](program/main.roc) (`Game.program`, `game/Game.roc:152-162`), [`program/build.sh`](program/build.sh) -> `build-midway.sh`             |
| `[interfaces.web].mode` / `route`       | `adapter` / `/paper-comet`                                                                                                                           | `app.toml:14-15`, [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) -> `build-midway.sh`                                                                       |
| `[platforms].supported` / `wasm_bundle` | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) / `web/paper-comet-web.wasm` | `app.toml:18-21`, [`stdio/main.roc`](stdio/main.roc) (`Inspect.stdio(Game.program)`), [`stdio/build.sh`](stdio/build.sh)                                                    |
| `[platforms].purity` / `permissions`    | `impure` / `["time.tick"]`                                                                                                                           | `app.toml:22-23`, `wants = \|m\|` at `game/Game.roc:1225-1226` (`OptionalCap.filter_wants_caps` + `id_raw_wants` `L1228-1229`); `143` inline `expect` checks (`L1491-1785`) |

## Host ABI & Platform Contracts

`paper-comet` targets all 8 platforms declared in [`app.toml`](app.toml) (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/paper-comet"`, `wasm_bundle = "web/paper-comet-web.wasm"`) via three Roc platform entrypoints (`program/main.roc`, `web/main.roc`, `stdio/main.roc`):

- **`roc-world`** (`program/main.roc` -> `Game.program` at `game/Game.roc:152-162` via [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) (Wasm32 8-callback Plaza ABI v1: 16 `plaza_*` exports + `memory`, `plaza_abi_version() -> 1`, plus paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) for wasm32 host execution (`program/paper-comet.wasm`).
- **`roc-web-wasm`** (`web/main.roc` -> `Game.program` at `game/Game.roc:152-162` via [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) (Web Wasm ABI v1: 14 `web_*` exports + `memory`, `web_abi_version() -> 1`, 12 required + 2 optional diagnostic exports) for browser WASM adapter delivery at `/paper-comet`.
- **`roc-stdio`** (`stdio/main.roc:12` -> `Inspect.stdio(Game.program)` via [`id-midway-kit`](../../packages/id-midway-kit/package.roc) and [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)): Bridges the shared `Game.program` contract to the native `x64musl` and `arm64musl` line-mode stdio CLI (built as `x64musl` by `stdio/build.sh` via `../../scripts/build-midway.sh`; `stdio/paper-comet-stdio`; see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md) and [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml:22-23`)**: `purity = "impure"`, `permissions = ["time.tick"]`.
- **Runtime `wants` (`game/Game.roc:1225-1229`)**: `wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))` where `id_raw_wants = |m| RocCap.beat_subscription(m.x > 0 and !over(m) and !m.paused, beat_ms(m))` subscribes to host `time.tick` beats only while airborne, unpaused, and active, conforming to the [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Audit status**: Impure manifest declaration, `["time.tick"]` permission, and `beat_subscription` `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (manifest census via [`roc_app_census.py`](../../scripts/roc_app_census.py); flat `r3` patch-series handoff follows the [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (nightly Roc game app build and contract checks, daily at `07:17 UTC` via `17 7 * * *`, plus `workflow_dispatch`).
