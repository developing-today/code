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
continues at Loop 2+ with faster hazards, shorter spawn intervals, and more
Sparks. The bonus timer drains as you play; hazards, hard falls, shaft pits,
the Ape, and an empty bonus each cost one of 3 lives. At 0 lives the run is
**lost** (`GAME OVER` with final/best score); `[Next]` or `[Restart]` starts a
fresh climb with the best score kept. The view always shows the current
`Goal:` line and a named `DANGER:` warning when a hazard is close, the bonus
is almost out, the Ape is pounding, or a hammer is expiring.

## Controls

Declared button row in the view (same commands via the default-controls deck,
the text box, and the Quake terminal):

`[Left] [Right] [Up] [Down] [Jump] [Hint] [Next] [Pause] [Restart] [Help]`

- **Move**: `a` / `d`, `left` / `Left` / `right` / `Right`, or Left / Right arrow keys
- **Climb ladders**: `w` / `s`, `up` / `Up` / `climb` / `down` / `Down`, or Up / Down arrow keys (disabled while an Iron Hammer is active)
- **Jump**: `space` / `j` / `z` / `jump` / `Jump` (includes coyote time, input buffer, and jump-over scoring: `+100` single, `+300` double, `+500` triple+)
- **Hint**: `hint` / `Hint` / `goal` — contextual goal/danger tip; does not advance time
- **Next**: `next` / `Next` — wait one tick while playing (also `wait`); closes Help, resumes from Pause, and restarts after a loss
- **Pause / Resume**: `p` / `pause` / `Pause` / `resume`
- **Help**: `?` / `h` / `help` / `Help`
- **Restart**: `r` / `reset` / `restart` / `Restart`

Unknown words are ignored whole — they are never decomposed into single-key
commands.

## Contracts & Data

- **Sprites**: Exposes `Game.palette` (33-color Grove/id-sprites-compatible indexed palette, index `0` transparent), `Game.sprites` (8×8 indexed frames for `hero`, `ape`, `barrel`, `spark`, `hammer`, and `rivet`), and `Game.sprite_manifest_json`.
- **Records**: Emits `stage`, `loop`, `lives`, `score`, `best_score`, `bonus`, `rivets_left`, `hammer_ticks`, `paused`, `phase`, `audio_cues` (per-transition SFX events: `jump`, `pickup`, `powerup`, `hit`, `explosion`, `boss`, `levelup`, `hurt`, `combo`, `score`), `mml`, `music` (`{ theme: "arcade", boss, intensity, mml }`), compact `scene` JSON summary, and `app_result`.
- **Determinism & Persistence**: All coordinates use exact signed 64-bit integers (`I64`, zero floats) with `id-rng` xorshift64 transitions and strictly validated JSON `snapshot`/`restore`.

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
