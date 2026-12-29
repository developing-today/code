# Star Swarm

_Galaga_-inspired pure Roc formation shooter for `roc-world`, `roc-web-wasm`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`, and `roc-stdio`.

**Goal:** clear the Wave 8 Swarm Queen for **CAMPAIGN CLEAR** (+2000 campaign bonus on top of the wave bonus), then `[Next]` continues into endless escalating waves (to wave 9999) or `[Restart]` starts a new run keeping `best_score`. Losing the last ship is game over (`[Restart]` retries, `[Challenge]` starts a fresh bonus-stage run). Clearing a non-challenge wave also restores 1 life (max 5) and earns an EMP restock (only if the wave had kills). The HUD always shows `SCORE`/`BEST`/`GRADE`: grade **S–F** grades net score (score − assist debt) and wave progress — any debt caps the grade at B, 75+ debt at C, and a mercy run at A. Clearing a wave raises **pressure** (more/faster divers and boss volleys); losing a ship eases it, and restarting after a genuine loss is a mercy start (extra EMP, pressure eased, grade capped at A).

## Controls

| Input                                                         | Action                                                                                                                                                                                                                                                                                            |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Left` / `Right` / `A` / `D` (`left` / `right` / `move left`) | Move fighter horizontally, 2 cols/step (clamped in bounds)                                                                                                                                                                                                                                        |
| `Space` / `Up` / `W` / `J` / `Z` / `F` (`fire` / `shoot`)     | Fire laser (twin parallel lasers in Dual-Fighter mode)                                                                                                                                                                                                                                            |
| `X` / `K` / `S` / `Down` (`emp` / `bomb`)                     | Overdrive EMP: clears enemy bullets, cancels tractor beams, damages swoopers & boss (disabled in challenge stages; no-charge and laser-cap presses explain themselves)                                                                                                                            |
| `P` (`pause` / `resume`)                                      | Toggle pause / resume (freezes ticks, timers, and `time.tick:120` subscription)                                                                                                                                                                                                                   |
| `H` / `?` (`help`)                                            | Toggle full in-game controls & enemy legend overlay (pauses ticks and `time.tick:120`)                                                                                                                                                                                                            |
| `I` (`hint` / `tip`)                                          | State-aware tactical hint in the banner (goal, rescue, boss, last ship), priced and capped: 3 per run, +25 assist debt each (cap 150). Debt survives reset/quit/restore, caps the grade, and is paid down 25 per wave-clear advance. No hints between runs                                        |
| `C` (`challenge`)                                             | Jump to the next challenge/boss stage: from a cleared wave it is an earned choice; from a fresh start or game over it skips waves, so it costs +25 assist debt and grants no EMP restock; mid-wave it reports where that stage is instead of skipping the fight                                   |
| `Q` (`quit`)                                                  | Forfeit the run now (counts as a loss; +25 assist debt if the run had progress)                                                                                                                                                                                                                   |
| `N` / `Enter` (`next` / `continue`)                           | Advance after a stage clear; after game over, restart; from the help overlay mid-wave, close the overlay                                                                                                                                                                                          |
| `R` (`restart` / `reset`)                                     | Advance after a stage clear; otherwise restart keeping `best_score` and assist debt. A mid-run restart with progress is a forfeit (+25 debt, hint count kept, no mercy ease), so reset cannot farm hints or an easier run. Each restart shifts the RNG by run count, so replays are not identical |

A declared, state-aware verbatim `Buttons:` row renders on the second-to-last row — e.g. `Buttons: [Left] [Fire] [Right] [EMP] [Help]` while playing (`[Pause]` replaces `[EMP]` in a challenge stage or with no EMP charges, so no offered button is dead), `Buttons: [Next] [Challenge] [Restart] [Help]` after a clear, `Buttons: [Restart] [Challenge] [Help]` after game over, `Buttons: [Resume] [Hint] [Restart] [Help]` paused (the priced `[Hint]` button appears only while hints remain), and `Buttons: [Help] [Hint] [Resume] [Restart]` under the help overlay (won/lost swap in `[Next]`/`[Challenge]`) — above an always-visible goal/controls legend on the bottom row (`row 24`). Every button label is also a typed command, so the default-controls deck, text box, and Quake-style terminal all drive the same actions. Typed words are normalised: case, surrounding spaces/brackets, and one trailing `!` or `.` are ignored (`Left`, `[left]`, `fire!` all work). Junk and dead commands (unknown words/keys, `[Next]` mid-wave, moving/fire/EMP while paused or between runs, hints between runs or past the cap) get an `ERROR:` banner with zero gameplay change instead of misfiring their letters as keys or failing silently.

Imminent threats override the status line with a named red **DANGER** warning: `DANGER: TRACTOR BEAM CHARGING - MOVE!` (the 2-tick telegraph), `DANGER: TRACTOR BEAM - MOVE OFF BEAM!`, `DANGER: INCOMING FIRE - MOVE!`, `DANGER: DIVER INBOUND - MOVE OR [EMP]!`, and `DANGER: LAST SHIP - ...`; the Queen's Phase 2 and dropping to your last ship announce themselves the same way.

## Enemies & Mechanics

- **Drones** (`<o>`, 50 pts / 80 diving): formation escorts. Waves 5+ upgrade the front Drone row to armored **Shield Drones** (`[=]`, 2 HP; 3 HP on waves 10+). Dive launches also escalate endlessly: up to 4 simultaneous divers from wave 5 and 5 from wave 9, on a launch cadence that tightens to every 4 ticks from wave 12.
- **Wasps** (`\W/`, 80 pts / 120 diving): curved sine-wave dive-bombers that fire aimed plasma orbs.
- **Flagship Commanders** (`{V}`, 2 HP, 150 pts / 250 diving): rally up to 2 adjacent Drones as wingman escorts and periodically deploy a **Tractor Beam** (`|:|`) at row 12 with a 2-tick telegraph before capture engages.
- **Tractor-Beam Capture & Dual-Fighter Rescue**: Getting caught in a Tractor Beam with spare lives captures one reserve ship above the Flagship (`[A]`). Destroying that Flagship rescues the ship into **Dual-Fighter** mode (`/A^A\`) — twin parallel lasers, **1.5× score multiplier**, a rescue bonus (+500 diving / +300 in formation), and a wider hitbox (taking a hit drops the wingman instead of costing a life).
- **Swarm Queen Boss** (`<Q^Q>`, waves 4, 8, 12, ...): multi-phase boss wave (`boss_phase` 1 → 2 at ≤ 50% HP with faster sweep, triple fan volleys, Drone reinforcements, and faster MML tempo).
- **Challenge Bonus Stages** (every 3rd wave that is not a boss wave: 3, 6, 9, 15, ...; wave 12 is a boss wave): 12 non-lethal curved fly-by enemies (~4.0–5.8s window; EMP disabled). Awards `100 × combo` per kill plus `kills × 50` and `+1000 PERFECT` if all 12 are cleared. Idling until the flyers leave is a **miss**: no bonus, no EMP restock, and pressure eases instead of rising.
- **Power-Ups**: `R` (Rapid Fire — faster bullets & higher salvo cap), `S` (Energy Shield — absorbs 1 hit, or blocks _and cancels_ a Tractor Beam so it cannot re-capture after the block), `E` (EMP charge, max 3).
- **Combo Multiplier**: Chaining kills within 14 ticks scales score up to `8×`.

## Records, Audio & Sprite Contracts

`Game.program.records` emits compact JSON containing:

- `score`, `best_score`, `lives`, `wave`, `stage`, `phase`, `paused`, `enemies_left`, `combo`, `dual_fighter`, `emp`, `boss_phase`, `ticks`, `ship_x`, `grade`, `net_score`, `assist_debt`, `hints_used`, `pressure`, `runs`, `mercy`
- `audio_cues`: array of events triggered this tick (`"shoot"`, `"hit"`, `"explosion"`, `"pickup"`, `"powerup"`, `"boss"`, `"levelup"`, `"hurt"`, `"combo"`, `"dash"`)
- `music`: `{ "theme": "arcade", "boss": <bool>, "intensity": <0..1>, "mml": "<MML>" }`
- `mml`: top-level mirror of the active MML chiptune string (`t`, `v`, `o`, `l`, `a-g`/`r`)
- `scene`: compact bounded summary `{ "w": 48, "h": 22, "stage": ..., "px": ..., "dual": ..., "shield": ..., "entities": [...] }`
- `app_result`: standard `id` score outcome (`app_id: "star-swarm"`, `result_kind: "score"`, outcome `campaign_clear` / `wave_clear` / `game_over` / `in_progress`, summary carries the grade)

Snapshots are additive: new snapshots carry `debt`/`assists`/`pressure`/`runs`/`mercy` plus a tamper-evident `seal` checksum over every gameplay field — a present-but-wrong seal restores to a fresh game instead of the forged state. Legacy snapshots without those keys still restore (zero debt/hints, neutral pressure), with impossible combinations normalised (won with enemies left, captured flag with no captor, combo without a timer, best below net score).

`Game.sprites` also exports 8 indexed pixel-matrix sprite definitions (`star-swarm/player`, `dual-player`, `drone`, `wasp`, `flagship`, `queen`, `beam`, `powerup`) following the `id-sprites` 0–32 palette convention.

## Manifest & Wants Contract (`app.toml`)

- **App:** `id = "star-swarm"`, `name = "Star Swarm"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "shooter"]`
- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/star-swarm"`
- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`, `roc-stdio`
- **Surface & bundle:** `default_surface = "screen"`, `line_mode = false`, `wasm_bundle = "web/star-swarm-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`. While `phase == "playing"` and neither paused nor showing help, `Game.program.wants` subscribes to `{"v":1,"subscribe":["time.tick:120"],"requests":[]}`; otherwise `subscribe` is empty.

## Verification

`game/Game.roc` carries 64 inline `expect` tests (exercised via `roc test pkgs/id/apps/star-swarm/game/main.roc`) and `stdio/main.roc` carries 11 inline `expect` tests. Checked-in build scripts live at `program/build.sh`, `web/build.sh`, and `stdio/build.sh`.

```bash
roc test pkgs/id/apps/star-swarm/game/main.roc
roc test pkgs/id/apps/star-swarm/stdio/main.roc
roc check pkgs/id/apps/star-swarm/program/main.roc
roc check pkgs/id/apps/star-swarm/web/main.roc
bash pkgs/id/apps/star-swarm/program/build.sh
bash pkgs/id/apps/star-swarm/web/build.sh
bash pkgs/id/apps/star-swarm/stdio/build.sh
```

## Host ABI & Platform Contract

`star-swarm` targets all 8 `id` host platforms declared in `app.toml` (`roc-world`, `roc-web-wasm`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`, `roc-stdio`) with `default_surface = "screen"`, `line_mode = false`, `purity = "impure"`, `permissions = ["time.tick"]`, and `[interfaces.web]` `mode = "adapter"` on route `/star-swarm` (`wasm_bundle = "web/star-swarm-web.wasm"`).

- **`roc-world` native host (`program/main.roc` -> `Game.program`):** exports the 10-function `RocStr` host ABI specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **`roc-web-wasm` browser host (`web/main.roc` -> `Game.program`):** exports the WASM32 linear-memory ABI specified in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **`roc-stdio` line host (`stdio/main.roc`):** wraps `Game.program` in a custom `{ game : Game.State, reply : Str }` state adapter for the newline-delimited host in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **`wants` capability contract (`game/Game.roc:2323-2341`):** emits `{"v":1,"subscribe":["time.tick:120"],"requests":[]}` while `model.phase == "playing"`, `!model.paused`, and `!model.show_help`, and `{"v":1,"subscribe":[],"requests":[]}` otherwise, matching `purity = "impure"` and `permissions = ["time.tick"]` in `app.toml`.
