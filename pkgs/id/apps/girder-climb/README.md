# Girder Climb

Four-stage arcade ladder-and-barrel platformer built on `roc-world` (also targeting `roc-web-wasm` and `roc-stdio`).

## Stages

1. **Barrel Foundry** — Sloped steel girders, solid and broken ladders, deterministic RNG + player-X-biased rolling barrels, an oil drum that ignites chasing Sparks, and two grab-and-smash **Iron Hammers** (temporarily locking ladders for classic risk-reward).
2. **Conveyor Factory** — Alternating horizontal conveyor belts pushing both the climber and **Cement Tubs** toward the central oil drum, out-of-phase retracting top ladders, and bonus pickups.
3. **Elevator Shafts** — Dual moving vertical elevator columns spanning lethal drop pits, paired with bouncing **Coil Springs** following parabolic arcs across the top girder.
4. **Rivet Summit (Boss Finale)** — Eight golden rivets anchoring the giant iron tower under the **Iron Ape** boss. Pull all 8 rivets while dodging Sparks and ground-pounds to collapse the tower, rescue the captive, and advance to **Loop 2+** at escalating speed and aggression.

## Goal, win & lose

Clear Stages 1–3 by climbing the `H` ladders to the captive (`&`) on the summit
deck. On Stage 4, pull all 8 golden rivets (`R`, +200 each, step clear of the
gap) to drop the Iron Ape, bank the clear bonus, and **win the loop** — play
continues at Loop 2+ with faster hazards, shorter spawn intervals, more
Sparks, and a shrinking bonus clock (5000 → 4500 → … → 2500 floor). The
bonus timer drains as you play; hazards, hard falls, shaft pits,
the Ape, and an empty bonus each cost one of 3 lives. At 0 lives (or on
`[Quit]`, which forfeits) the run is **lost** (`GAME OVER` with final/best
score and S–F **grade** on the grade-effective score: S ≥25000, A ≥18000,
B ≥12000, C ≥7000, D ≥3000, else F — a short/scoreless loss grades F; also
shown live as `GRADE:` and in records as `grade`). Losing or quitting grants
**relief** (cap 2): the next run spawns hazards slower, ticks slower in
real time, and gets +500 bonus-clock per level — but relief bonus is time
only (clear points cap at the standard loop bonus) and each level shaves
400 off the grade-effective score, so farming losses is never
grade-positive. Winning a loop spends all relief and escalates (faster
hazards/clock, shrinking bonus). `[Next]` or `[Restart]` starts a fresh
climb with seed and best kept, hint debt and relief carried over (neither
can be laundered by resetting), and hazard RNG reseeded per run so the
same seed never deals the identical board twice in a row. Every state
labels `GOAL:`, `DANGER:` (`none` when safe, otherwise the named hazard /
dying bonus / pounding Ape / expiring hammer / frozen world), `SCORE:`,
and `GRADE:`.

## Controls

Verbatim, state-aware button row in the view (same commands via the
default-controls deck, the text box, and the Quake terminal; only buttons
that do something in the current state are declared):

- Playing at spawn (no ladder underfoot): `Buttons: [Left] [Right] [Jump] [Hint] [Next] [Pause] [Restart] [Help] [Quit]` — `[Up]`/`[Down]` appear only at a climbable ladder (never while a hammer locks ladders), `[Left]`/`[Right]` vanish at a dead end, `[Jump]` vanishes on a ladder, and `[Hint]` vanishes at the hint-debt cap
- Paused: `Buttons: [Next] [Pause] [Hint] [Restart] [Help] [Quit]`
- Help open: `Buttons: [Next] [Help] [Hint] [Restart] [Quit]`
- Game over: `Buttons: [Next] [Restart] [Hint] [Help]`

Each successful move/climb/jump advances the world exactly one tick
(hazards, bonus clock, hammer, elevators, conveyors), so button/text-only
play faces the same danger and clock as real-time `time.tick` play — the
stage cannot be walked with the world frozen. Blocked input does not tick.

- **Move**: `a` / `d`, `left` / `Left` / `LEFT` / `[Left]` / `west` (and right/east mirrors), or Left / Right arrow keys
- **Climb ladders**: `w` / `s`, `up` / `Up` / `climb` / `Climb` / `down` / `Down` / `[Up]` / `[Down]`, or Up / Down arrow keys (disabled while an Iron Hammer is active)
- **Jump**: `space` / `j` / `z` / `jump` / `Jump` / `[Jump]` / `hop` (includes coyote time, input buffer, and jump-over scoring: `+100` single, `+300` double, `+500` triple+)
- **Hint**: `hint` / `Hint` / `[Hint]` / `goal` / `GOAL` — contextual goal/danger tip; does not advance time, but each use adds **hint debt** (cap 6, −150 grade-effective points each; clearing a stage repays 1, a loop 2; debt survives restart/quit/loss and travels in snapshots; at the cap Hint answers `ERROR:` and its button is omitted)
- **Next**: `next` / `Next` / `[Next]` / `continue` — wait one tick while playing (also `wait` / `tick`); closes Help, resumes from Pause, and restarts after a loss
- **Pause / Resume**: `p` / `pause` / `Pause` / `[Pause]` toggles pause (press again to resume); `resume` / `[Next]` also resumes
- **Help**: `?` / `h` / `help` / `Help` / `[Help]`
- **Restart**: `r` / `reset` / `restart` / `Restart` / `[Restart]`
- **Quit**: `q` / `quit` / `Quit` / `[Quit]` — forfeits the run (lost phase, relief granted, hint debt kept); `ERROR:` once already game over

Bracketed button labels typed in the text box / Quake terminal work exactly
like the declared buttons, in any case (`[left]`, `[QUIT]`). Unknown words,
arity junk (`left right`, `left 2`, leading spaces), and malformed or
cap-less JSON are ignored whole — never decomposed into single-key
commands — and answer with an `ERROR: Unknown command` notice instead of
silence; blocked moves (edge of
girder, no climbable ladder, mid-jump climb, ladder jump, hammer-locked
ladder), empty input, `resume` when not paused, Escape with nothing open,
and input while paused / in Help / after game over likewise answer
`ERROR: …` with zero state change (position, facing, ticks, and score
untouched).
The Iron Ape is too big to smash: touching it costs a life even with a
hammer active (the `DANGER:` line warns when it is close).

## Contracts & Data

- **Sprites**: Exposes `Game.palette` (33-color Grove/id-sprites-compatible indexed palette, index `0` transparent), `Game.sprites` (8×8 indexed frames for `hero`, `ape`, `barrel`, `spark`, `hammer`, and `rivet`), and `Game.sprite_manifest_json`.
- **Records**: Emits `stage`, `loop`, `lives`, `score`, `best_score`, `bonus`, `rivets_left`, `hammer_ticks`, `paused`, `phase`, `grade` (grade-effective), `hint_debt`, `relief`, `run`, `audio_cues` (per-transition SFX events: `jump`, `pickup`, `powerup`, `hit`, `explosion`, `boss`, `levelup`, `hurt`, `combo`, `score`), `mml`, `music` (`{ theme: "arcade", boss, intensity, mml }`), compact `scene` JSON summary, and `app_result`.
- **Determinism & Persistence**: All coordinates use exact signed 64-bit integers (`I64`, zero floats) with `id-rng` xorshift64 transitions and strictly validated JSON `snapshot`/`restore`. Restore rejects states the game never deals: more than 3 lives, bonus above the loop+relief cap or off the 100-grid, invented/duplicate pickup points, off-stage hammers, hazards the stage never spawns (springs only Stage 3, tubs only Stage 2, barrels Stages 1/4, sparks Stages 1/2/4) or above dealt caps (sparks/springs/tubs), score above a per-loop bound, hint debt/relief/run above their caps (or wrongly typed), a cleared Stage 4 or summit-deck position still "playing", paused-and-lost, climbing-and-jumping, and off-stage elevator state. `hint_debt`/`relief`/`run` are additive snapshot fields omitted at their legacy defaults, so fresh snapshots are byte-identical to the legacy form and legacy snapshots restore with zero defaults; `grade` is computed, never stored.

## Manifest & Wants Contract (`app.toml`)

- **App:** `id = "girder-climb"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "platformer"]`
- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/girder-climb"`
- **Supported platforms (3):** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/girder-climb-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`. While `phase == "playing"` and neither paused nor showing help, `Game.program.wants` subscribes to `time.tick:<ms>` starting at `260 + relief * 20` ms and stepping down by `(loop - 1) * 30 + (stage - 1) * 10` to a `120` ms floor; otherwise it emits `{}`.

## Verification

```bash
roc check pkgs/id/apps/girder-climb/game/Game.roc
roc check pkgs/id/apps/girder-climb/game/main.roc
roc check pkgs/id/apps/girder-climb/program/main.roc
roc check pkgs/id/apps/girder-climb/stdio/main.roc
roc check pkgs/id/apps/girder-climb/web/main.roc
roc test pkgs/id/apps/girder-climb/game/main.roc
python3 -I pkgs/id/scripts/roc_app_ux_conformance.py --check
```
