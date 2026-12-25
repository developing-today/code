# Girder Climb

Four-stage arcade ladder-and-barrel platformer built on `roc-world` (also targeting `roc-web-wasm` and `roc-stdio`).

## Stages

1. **Barrel Foundry** — Sloped steel girders, solid and broken ladders, deterministic RNG + player-X-biased rolling barrels, an oil drum that ignites chasing Sparks, and two grab-and-smash **Iron Hammers** (temporarily locking ladders for classic risk-reward).
2. **Conveyor Factory** — Alternating horizontal conveyor belts pushing both the climber and **Cement Tubs** toward the central oil drum, out-of-phase retracting top ladders, and bonus pickups.
3. **Elevator Shafts** — Dual moving vertical elevator columns spanning lethal drop pits, paired with bouncing **Coil Springs** following parabolic arcs across the top girder.
4. **Rivet Summit (Boss Finale)** — Eight golden rivets anchoring the giant iron tower under the **Iron Ape** boss. Pull all 8 rivets while dodging Sparks and ground-pounds to collapse the tower, rescue the captive, and advance to **Loop 2+** at escalating speed and aggression.

## Controls

- **Move**: `a` / `d` or Left / Right arrow keys
- **Climb ladders**: `w` / `s` or Up / Down arrow keys (disabled while an Iron Hammer is active)
- **Jump**: `space` / `j` / `z` / `jump` (includes coyote time, input buffer, and jump-over scoring: `+100` single, `+300` double, `+500` triple+)
- **Pause / Resume**: `p` / `pause` / `resume`
- **Help**: `?` / `h` / `help`
- **Restart**: `r` / `reset`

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
