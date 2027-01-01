# Lantern Karts

Two drivers share one keyboard or touch screen, or race solo: whoever accelerates first races the CPU in the other kart (any key for the CPU kart takes it over for two-player). Race three laps (72 rows) across three circuits:

1. **Festival Route** — classic 24-row lantern loop (`=`, `>`/`<`, `~`, `#`, `*`).
2. **Harbor Switch** — tighter S-curves with `^` boost pads and `o` shield lanterns.
3. **Citadel Night** — technical chicane finale with boost pads, shields, and hazards.

Choose between three AI rival personalities before a race with **V** (`rival`):

- **Apex** — favors safe inside apex lanes and fuel, brakes on `~`, boosts clear straights.
- **Drafter** — hunts your lane when trailing for slipstream drafts and applies light rubber-banding.
- **Bully** — rushes boost pads and shields, blocks when narrowly ahead, and boosts aggressively.

| Driver | High gear | Low gear | Steer | Boost |
| ------ | --------- | -------- | ----- | ----- |
| A      | w         | s        | a / d | x     |
| B      | i         | k        | j / l | m     |

Additional controls: **C** (`circuit`) switches circuits between races, **V** (`rival`) cycles AI rival personality, **T** (`hint`) shows a tactical hint at a priced hint-debt cost (cap 9, docking score/grade and surviving reset/next/restore), **P**/**Esc** toggles pause (freezing `time.tick`), **H**/**?** toggles the controls and legend overlay (also freezing `time.tick`), **N**/**Enter** advances to the next circuit after a finish, `quit` forfeits a live race (grade F), and **R**/**reset** returns to the grid (replaying a live/won race adds an attempt penalty; a loss eases it). The view's `Buttons: [...]` row lists verbatim lowercase commands live in the current state, alongside GOAL/DANGER/SCORE/GRADE lines; junk or inapplicable input is a loud `ERROR` with no state change (stray host ticks are exact no-ops outside a live race).

## Mechanics

- High gear advances two rows per tick, low gear one. Steering moves one lane before advancing.
- Drafting 1 row behind your rival (1–2 rows on Circuits 2–3) in the same lane earns a free boost charge (`*`, up to 3).
- Safe low-gear cornering on `~` builds drift charge; every 2 clean drifts grant 1 boost charge.
- A boost (`x`/`m`) spends 1 charge to advance 2 extra rows; every intervening tile counts.
- Crossing a boost pad (`^`) grants 1 extra forward row.
- A shield lantern (`o`) arms 1 shield that absorbs the next `#` hazard or `~` overspeed skid without stopping.
- **#** triggers a skid unless shielded; crossing **~** in high gear/boost also skids outside the marked apex lane (`>`/`<`).
- Emits adaptive `synthwave` MML music (`records.mml` / `records.music`, scaling tempo on Circuits 1–3 and final lap), JSON-escaped SFX cues (`records.audio_cues` / `records.cues`), and a declarative 11×10 scrolling dual-track scene (`records.scene`) for `scene-canvas.mjs`.

## Manifest and platforms

`app.toml` declares `id = "lantern-karts"`, `name = "Lantern Karts"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"` (`source = "program/"`), and `[interfaces.web] mode = "adapter"` at route `/lantern-karts`.

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface and input:** `default_surface = "text"`, `line_mode = true`
- **Web bundle:** `web/lantern-karts-web.wasm`
- **Purity and permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`wants` subscribes to `time.tick:300` / `270` / `240` by circuit while racing and returns an empty subscription when idle, paused, showing help, or finished)

## Snapshots

Supports both compact legacy `K1`/`K2` replay snapshots (default Circuit 1 races; a fresh snapshot is unchanged) and hardened JSON `{"v":1,...}` snapshots (multi-circuit, rival AI, pause, best score, cup wins, plus additive hint-debt/attempts/forfeited fields) with overflow-safe bounded `restore()`; older snapshots without the new fields restore with zero debt/attempts. `snapshot` (`game/Game.roc:1382-1383`) wraps `snapshot_body(model)` with `HistorySave.with_list(..., "audio_cues", model.cues)` and `restore` (`L1385-1386`) preserves `"audio_cues"` via `HistorySave.keep_list(...)`.

## Records schema

`records : Model -> Str` ([`game/Game.roc`](game/Game.roc) `L1138-1192`) emits 22 top-level JSON keys:

| Group                | Exact JSON Keys & Types (`game/Game.roc:1138-1192`)                                                                                                                                                                                                                                                                                                             |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Race & scoring state | `a` (number), `b` (number), `score` (number), `best_score` (number), `circuit` (number), `stage` (number, mirrors `circuit`), `rival` (string), `paused` (boolean), `help` (boolean), `phase` (string, `"paused"` or winner/status), `cup_wins` (number), `hint_debt` (number), `attempts` (number), `forfeited` (boolean), `grade` (string), `drafts` (number) |
| Audio & scene        | `audio_cues` (string[]), `cues` (string[]), `mml` (string), `music` object (`theme: "synthwave"`, `boss`: boolean `final_lap and circuit == 3`, `intensity`: number, `mml`: string), `scene` (declarative 11×10 scrolling dual-track scene)                                                                                                                     |
| `app_result` object  | `app_id` (`"lantern-karts"`), `result_kind` (`"match"`), `players` (`["A", "B"]`), `outcome` (string), `summary` (`"<result> after A <a>/72, B <b>/72 on <circuit>"`)                                                                                                                                                                                           |

## Build and test

From the repository root (inside `nix develop ./pkgs/id` on a Fleet runner):

```sh
roc test pkgs/id/apps/lantern-karts/game/main.roc
bash pkgs/id/apps/lantern-karts/program/build.sh
bash pkgs/id/apps/lantern-karts/web/build.sh
bash pkgs/id/apps/lantern-karts/stdio/build.sh
```

All three `build.sh` scripts delegate to `pkgs/id/scripts/build-midway.sh`.

## Host ABI & Platform Contracts

- **Host & capability specs:** Conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) (16 `plaza_*` exports + linear `memory`), the [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md) (14 `web_*` exports + linear `memory`), and the [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol).
- **Adapter entrypoints:** `program/main.roc` (`../../../examples/roc-world/platform.roc`) and `web/main.roc` (`../../../examples/roc-web-wasm/platform.roc`) expose `Game.program`; `stdio/main.roc` (`../../../examples/roc-stdio/platform.roc`) wraps `Game.program` with `Inspect.stdio(Game.program)` from `id-midway-kit`.
- **Capability declarations:** `app.toml` declares `purity = "impure"` and `permissions = ["time.tick"]`, matching `game/Game.roc:975-995` (`wants` emits a v1 envelope subscribing to `time.tick:300` / `270` / `240` while racing and `"subscribe":[]` when idle, paused, showing help, or finished; covered by 48 inline `expect` tests).
- **Build wrapper contract:** `program/build.sh`, `web/build.sh`, and `stdio/build.sh` enforce a zero-argument interface (exiting with status `2` on unexpected arguments) and invoke [`pkgs/id/scripts/build-midway.sh`](../../scripts/build-midway.sh).

## Manifest Drift Audit (`app.toml`)

- **Audited against `origin/main` (`976c95182324`) on `2026-12-30T20:59:28Z`:**
  - [`app.toml`](app.toml) parses cleanly: `id = "lantern-karts"`, `name = "Lantern Karts"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/lantern-karts"`, `wasm_bundle = "web/lantern-karts-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`.
  - [`game/Game.roc`](game/Game.roc) exports `program` (`game/Game.roc:70`), subscribes to `time.tick:300`/`270`/`240` via `wants` while racing (`game/Game.roc:975-995`), and contains `48` inline `expect` assertions (`game/Game.roc:1458-1785`; updated from stale `45` and removed obsolete absent-script note above).
