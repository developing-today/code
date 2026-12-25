# Paper Comet

Guide a folded paper swallow across dusk mountain passes by balancing **wing folds**, **fuel regeneration**, **powered boosts**, and **wind currents**.

**Goal:** reach the `>` gate on every pass. Each pass starts frozen on the perch; your first move launches an **auto-glide clock** that drifts you one column east per beat unless you steer, and the clock tightens every pass (see Platforms). Win all passes to unlock the next seeded course; crash and you retry the same course against your ghost trace.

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

Use `reset` to start a new attempt on the same seed (preserving cumulative best score, best medal, and recording the prior attempt as a ghost trace). In the terminal, `tick` advances one passive glide beat once airborne (`x > 0`).

The view declares a button row — `Buttons: [Fold] [Glide] [Dive] [Boost] [Flare] [Restart] [Next] [Undo]` — for the host control deck, and every button label, plain word, capital, and arrow canonicalises to the existing tape tokens, so tapes/replays/snapshots only ever store `w`/`d`/`s`/`b`/`e`:

| Canonical | Also accepted |
| --- | --- |
| `w` | `W`, `fold`, `climb`, `up`, `ArrowUp`, `↑`, `k` |
| `d` | `D`, `glide`, `drift`, `right`, `ArrowRight`, `→`, `l` |
| `s` | `S`, `dive`, `down`, `ArrowDown`, `↓`, `j` |
| `b` | `B`, `boost`, `pierce`, `dash` |
| `e` | `E`, `flare`, `power`, `power climb` |
| `reset` | `restart`, `retry`, `r` (same course, ghost saved) |
| `next` | `continue`, `n` — after a win: next seeded course; after a crash: retry; ignored mid-run |
| `undo` | `u`, `z`, `Backspace` — rewinds exactly one move by replaying the tape prefix, including after a crash or a win; attempt and ghost are preserved, banked best score/medal are preserved on later attempts (on attempt 1 best recomputes from the rewound tape, keeping the snapshot round-trip exact; redoing the move restores the win) |
| `hint` | `h`, `?`, `help` — free, spends no move; the best-move hint is always rendered (see below) |
| confirm | `Enter`, `space`, `start`, `launch`, `go` — launches from the perch, or acts as `next` once the run is over |

The view also shows a `GOAL` line (gate row, columns left, clock state/rate), a live `SCORE` breakdown with medal pace (gold/silver/bronze pace drops permanently when burn or turbulence crosses a threshold), and a warning line: `DANGER` when no move is safe or the clock's auto-glide crashes on the next beat, `CAUTION` with the count of crashing vs safe moves, `CLOSE` within 2 columns of the gate, plus `LOW` when out of folds with fuel below flare cost, and `WIN`/`CRASH` end states with the Restart/Next options. A `HINT` line names the best-scoring safe move (goal/star/perch/pierce/thermal/tailwind landings outrank plain flight; fold/fuel costs break ties), or `WARN` when gliding would crash next or no safe move exists — pointing at Undo/Restart.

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

- **Score:** `100 × passes + 10 × stars + folds + 15 × pierced + 5 × tailwinds + (fuel // 5 on win) + medal_bonus`
- **Par targets:** `par_moves = stages × 12`, `par_fuel = stages × 20` (fuel spent by boosts and unpierced headwind drag)
- **Medals (on completion):**
  - **Bronze (`B`, +0):** Clear all stages
  - **Silver (`S`, +25):** Clear within `par_moves`, `fuel_spent <= par_fuel + 25`, `turbulence <= 1`
  - **Gold (`G`, +60):** Clear within `par_moves`, `fuel_spent <= par_fuel`, `turbulence == 0`, and `stars >= stages`

## Trajectory Preview, Trace Recording & Snapshots

- `view` renders the `GOAL` and live `SCORE`-breakdown/medal-pace lines, the 13×9 course, ASCII fuel bar, wind label, live 3-step glide preview (`:`), last-run ghost overlay (`+`), a 1-step `NEXT` lookahead strip for all 5 actions (`W`, `D`, `S`, `B`, `E`), the danger/close warning line, the best-move `HINT`/`WARN` line, and the declared button row (including `[Undo]`).
- `layout(m, w, h)` expands with a stage ribbon, medal par thresholds, and trace summary when `w >= 68`.
- `records` preserves `passes`, `folds`, `stars`, `perches`, and `app_result`, and adds fuel/wind/medal telemetry, `best_score`, `best_medal`, `attempt`, `tape`, `last_tape`, `trace`, and `last_trace` (arrays of `{"p","x","y","k"}` coordinates for multi-replay overlay).
- `snapshot` / `restore` use the canonical bounded format:
  `PC2|<seed>|<best_score>|<best_medal>|<attempt>|<last_tape>|<tape>`
  Rejects unsupported versions, invalid bytes, out-of-range fields, non-canonical moves, and forged stats by returning `init(0)`. Legacy `PC2` saves restore unchanged. Undo needs no format change: it replays a tape prefix, so the rewound state snapshots and restores exactly. One deliberate relaxation: the ghost (`last_tape`) is re-flown on the saved seed and may end early there — that is exactly the state after **Next**, where the winning tape from the prior course becomes the ghost on new terrain — so a truncated ghost replay is accepted (ghost only; the current tape is still canonical-checked by snapshot equality).

## Classic Seed-0 Route (Gold Medal)

Fly one line per pass (`dddddwddddwddsdddwddddwddddwddsdwddd`):

```text
dddddwddddwd
dsdddwddddwd
dddwddsdwddd
```

## Platforms & Capabilities

`app.toml` declares the runtime contract for `paper-comet` (`name = "Paper Comet"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"` with `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/paper-comet"`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/paper-comet-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`):** `game/Game.roc` calls `RocCap.beat_subscription(m.x > 0 and !over(m) and !m.paused, beat_ms(m))`, subscribing to `time.tick` only while airborne (`m.x > 0`), unpaused (`!m.paused`), and before the run ends — the clock is frozen on each pass's perch until the first move, then auto-glides (`d`) per beat. `beat_ms` tightens with progress: `max(750 - (pass - 1) × 100 - min(seed, 4) × 25, 400)` ms (seed 0: 750/650/550 across its 3 passes; seed 1's last pass: 425), replacing the old flat 650 ms.

Test and build each target from `pkgs/id`:

```sh
# Run the 116 inline `expect` tests in game/Game.roc
roc test apps/paper-comet/game/main.roc
bash apps/paper-comet/program/build.sh
bash apps/paper-comet/web/build.sh
bash apps/paper-comet/stdio/build.sh
```
