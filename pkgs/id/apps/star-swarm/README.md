# Star Swarm

*Galaga*-inspired pure Roc formation shooter for `roc-world`, `roc-web-wasm`, and `roc-stdio`.

## Controls

| Input | Action |
|---|---|
| `Left` / `Right` / `A` / `D` (`left` / `right`) | Move fighter horizontally (clamped in bounds) |
| `Space` / `Up` / `J` / `Z` / `F` (`fire`) | Fire laser (twin parallel lasers in Dual-Fighter mode) |
| `X` / `K` (`emp` / `bomb`) | Overdrive EMP: clears enemy bullets, cancels tractor beams, damages swoopers & boss |
| `P` (`pause`) | Toggle pause (freezes ticks, timers, and `time.tick:120` subscription) |
| `H` / `?` (`help`) | Toggle full in-game controls & enemy legend overlay (pauses ticks and `time.tick:120`) |
| `R` / `Enter` (`next` / `restart`) | Advance after stage clear or restart game keeping `best_score` |

An always-visible controls legend renders on the bottom row (`row 24`).

## Enemies & Mechanics

- **Drones** (`<o>`, 50 pts / 80 diving): formation escorts. Waves 5+ upgrade the front Drone row to armored **Shield Drones** (`[=]`, 2 HP).
- **Wasps** (`\W/`, 80 pts / 120 diving): curved sine-wave dive-bombers that fire aimed plasma orbs.
- **Flagship Commanders** (`{V}`, 2 HP, 150 pts / 250 diving): rally up to 2 adjacent Drones as wingman escorts and periodically deploy a **Tractor Beam** (`|:|`) at row 12 with a 2-tick telegraph before capture engages.
- **Tractor-Beam Capture & Dual-Fighter Rescue**: Getting caught in a Tractor Beam with spare lives captures one reserve ship above the Flagship (`[A]`). Destroying that Flagship rescues the ship into **Dual-Fighter** mode (`/A^A\`) — twin parallel lasers, **1.5× score multiplier**, a rescue bonus (+500 diving / +300 in formation), and a wider hitbox (taking a hit drops the wingman instead of costing a life).
- **Swarm Queen Boss** (`<Q^Q>`, waves 4, 8, 12, ...): multi-phase boss wave (`boss_phase` 1 → 2 at ≤ 50% HP with faster sweep, triple fan volleys, Drone reinforcements, and faster MML tempo).
- **Challenge Bonus Stages** (waves 3, 6, 9, ...): 12 non-lethal curved fly-by enemies (~4.0–5.8s window; EMP disabled). Awards `100 × combo` per kill plus `kills × 50` and `+1000 PERFECT` if all 12 are cleared.
- **Power-Ups**: `R` (Rapid Fire — faster bullets & higher salvo cap), `S` (Energy Shield — absorbs 1 hit or blocks Tractor Beam), `E` (EMP charge, max 3).
- **Combo Multiplier**: Chaining kills within 14 ticks scales score up to `8×`.

## Records, Audio & Sprite Contracts

`Game.program.records` emits compact JSON containing:

- `score`, `best_score`, `lives`, `wave`, `stage`, `phase`, `paused`, `enemies_left`, `combo`, `dual_fighter`, `emp`, `boss_phase`, `ticks`, `ship_x`
- `audio_cues`: array of events triggered this tick (`"shoot"`, `"hit"`, `"explosion"`, `"pickup"`, `"powerup"`, `"boss"`, `"levelup"`, `"hurt"`, `"combo"`, `"dash"`)
- `music`: `{ "theme": "arcade", "boss": <bool>, "intensity": <0..1>, "mml": "<MML>" }`
- `mml`: top-level mirror of the active MML chiptune string (`t`, `v`, `o`, `l`, `a-g`/`r`)
- `scene`: compact bounded summary `{ "w": 48, "h": 22, "stage": ..., "px": ..., "dual": ..., "shield": ..., "entities": [...] }`
- `app_result`: standard `id` score outcome (`app_id: "star-swarm"`, `result_kind: "score"`)

`Game.sprites` also exports 8 indexed pixel-matrix sprite definitions (`star-swarm/player`, `dual-player`, `drone`, `wasp`, `flagship`, `queen`, `beam`, `powerup`) following the `id-sprites` 0–32 palette convention.

## Verification

```bash
roc test pkgs/id/apps/star-swarm/game/main.roc
roc test pkgs/id/apps/star-swarm/stdio/main.roc
roc check pkgs/id/apps/star-swarm/program/main.roc
roc check pkgs/id/apps/star-swarm/web/main.roc
bash pkgs/id/apps/star-swarm/web/build.sh
```
