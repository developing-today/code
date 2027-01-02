# Ribbon Rush

Guide your growing ribbon across three escalating neon stages while dodging your own tail, rock barriers, patrolling hazards, and pursuit AI. Stages unlock in order — there is no stage-skip — and clearing all three wins the run.

Every view shows a `GOAL:` line (fruit target, stage, grade on completion), a `DANGER:` line (hazard moving onto your tile, wall/rock/hazard/ribbon ahead, adjacent hazard, low time, last life, shield), and a state-aware `Buttons:` row listing verbatim command tokens valid in the current state (e.g. `Buttons: w a s d up down left right x shed e dash t hint v skill p pause escape h ? help r reset` at Stage 1 start; shed/dash/hint/skill tokens only appear when they would actually fire). Tokens work exactly as typed — case-insensitive — in the deck, text box, and Quake terminal alike. Junk or unavailable input (unknown words, bracketed labels, multi-token input) never executes or fails silently: it sets a visible `ERROR:` status explaining why, with zero game-state change and no turn consumed.

## Stages

| Stage | Name          | Fruits | Turns | Hazards                                                                       |
| ----- | ------------- | ------ | ----- | ----------------------------------------------------------------------------- |
| 1     | Garden Grid   | 6      | 60    | 4 rocks, rail beetle (`!`, mirrored on Hard)                                  |
| 2     | Rail Crossing | 6      | 68    | Bunker rocks, rail beetle (`!`), vertical sentinel (`S`)                      |
| 3     | Neon Gauntlet | 7      | 76    | Fortress pillars, rail beetle (`!`), sentinel (`S`), Stalker pursuit AI (`K`) |

## Controls and tactics

| Key                                                       | Action                                                                                                                                                                                                                                                      |
| --------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `w` `a` `s` `d` / Arrow keys / `up` `down` `left` `right` | Steer one tile (border bumps and reversals into your tail are refused with a notice and cost no time; coasting into a wall on the clock costs a life)                                                                                                       |
| `x` / `shed`                                              | One-shot Shed: drops entire tail to allow a 180° reversal (refilled by Golden Bonus Star `$`; refused with a notice when spent or when the tail is already empty)                                                                                           |
| `e` / `dash`                                              | Dash Boost: spends 2 tail segments to surge 2 tiles forward and phase past mid-tile hazards (4-turn cooldown; cooldown/short-tail/wall/rock/own-ribbon-blocked dashes are refused with an `ERROR:` status)                                                  |
| `t` / `hint`                                              | Hint: suggests a safe step toward the fruit. Costs 25 points, max 3 per stage, never advances the clock                                                                                                                                                     |
| `p` / `escape` / `pause` / `resume`                       | Toggle Pause (freezes clock subscription and ticks)                                                                                                                                                                                                         |
| `h` / `?` / `help`                                        | Toggle boxed Help & Legend overlay (`escape`, `enter`, or `space` closes help first)                                                                                                                                                                        |
| `v` / `skill`                                             | Cycle skill on Stage 1 before any move or hint: Easy (`600` ms), Normal (`420` ms), Hard (`300` ms); locked once the run starts and on Stages 2–3, so carried score cannot be re-priced. On the loss screen, `v` re-picks skill for the retry (loss easing) |
| `n` / `next` / `enter` / `space`                          | Advance to the next stage after clearing Stage 1 or 2; on the final clear, `enter`/`space` starts a new run with skill escalated one tier (Hard stays Hard)                                                                                                 |
| `enter` / `space` (after a loss)                          | Retry the current stage shielded for 2 turns, keeping seed and the skill picked on the loss screen; score resets                                                                                                                                            |
| `r` / `reset`                                             | Restart the current stage at any time, keeping seed and skill; score resets so retrying cannot farm carried points (after a loss, `r` is the shielded retry)                                                                                                |

Each ordinary move frees the oldest tail tip. Eating a fruit (`*`) grows your tail and builds your combo chain (`Combo xN`). After fruit 3 on each stage, a Golden Bonus Star (`$`) spawns briefly for `+150` points and refills your shed. All hazards telegraph their next cell with `+`. Near-miss grazes reward `+10` style points on Stages 2–3 or during a dash, capped at 10 scoring grazes per stage and never paid while invulnerable, so oscillating next to a hazard cannot farm score.

Scoring: `100` per fruit, combo/dash/graze/bonus-star points, and a clear bonus of `120` (Normal) plus unused turns and `+30` for an unused shed; Hard pays `+100` more clear bonus and Easy `100` less, and each hint deducts `25`. Stage 1 preserves the classic Normal formula (seed-zero route scores `781`). Clearing a stage carries the score forward and adds `+1` life. Letter grades: clear grades scale with stage (`S`/`A`/`B`/`C` at `850`/`750`/`650` × stage points; the classic `781` clear is an `A`), a loss one fruit short grades `D`, otherwise `F`.

## Records, audio, and scenes

`records : Model -> Str` ([`game/Game.roc`](game/Game.roc) `L966-1015`) is JSON-encoded with `RocJson` and emits 20 top-level keys:

| Group                | Exact JSON Keys & Types (`game/Game.roc:966-1015`)                                                                                                                                                                                                       |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Run & gameplay state | `seat` (`1`), `humans` (`1`), `difficulty` (number), `cpu` (`false`), `score` (number), `p1` (number), `turns` (number), `stage` (number), `lives` (number), `combo` (number), `grazes` (number), `hints` (number), `grade` (string), `paused` (boolean) |
| Audio & cues         | `cues` (string[]), `audio_cues` (string[]), `mml` (string), `music` object (`theme: "synthwave"`, `boss`: boolean `stage >= 3`, `intensity`: number, `mml`: string)                                                                                      |
| Declarative scene    | `scene` (`theme: "dusk"` 11×9 tilemap, player, tail segments, fruit/bonus pickups, hazard entities, next-turn telegraph beams, and burst particles compatible with `scene-canvas.mjs`)                                                                   |
| `app_result` object  | `app_id` (`"ribbon-rush"`), `result_kind` (`"completion"`), `players` (`["p1"]`), `score` (number), `outcome` (string `m.phase`), `summary` (`"Ribbon Rush <phase> on <level> S<stage>, <pts> points"`)                                                  |

Cue arrays emit event tags from `start`, `move`, `fruit`, `combo`, `bonus`, `shed`, `dash`, `graze`, `hurt`, `win`, `loss`, `pause`, `resume`, `help`, `hint`, `reject`.

Snapshots (`snapshot` at `game/Game.roc:1020-1062`, `restore` at `game/Game.roc:1086-1110`) keep legacy `RR1` replay compatibility (5–65 bytes, `RR1<seed><difficulty><path>`) for classic Stage 1 saves — `RR1` is only emitted when replaying the recorded path reproduces the state exactly, so pause/resume and help-close states (whose `resume` cue is not in the path) emit exact `RR2` instead — and emit bounded, overflow-safe `RR2` JSON snapshots (`<= 4096` bytes, 28 JSON keys with `v = 2`) for full multi-stage state. `RR2` gained additive `hints`/`notice` fields; older `RR2` saves without them restore with defaults. Restore clamps out-of-range fields to reachable states, rejects >18-digit/negative numbers without trapping, sanitizes paths (truncated to `turns`)/cues (known-cue allowlist, deduped)/notices, caps lives by stage number, fruit/combo/grazes by turns/fruit, cooldowns/shield/bonus-TTL to their real maxima, `bonus_pts` to per-stage legit maxima (`450`/`2200`/`4000`, carried-only at stage entry), tail length to `3 + fruit` with unique non-rock segments touching the head, the bonus star to its stage spawn tile after fruit 3, and the Stage 3 stalker to a present non-rock tile; a `turns == 0` save is coerced to stage-entry shape, live heads are sanitized out of rocks/fruit/hazards, and inconsistent phases coerce to live play — a claimed `won` without the fruit or `lost` with lives and time left is downgraded, and `lives == 0` coerces to `phase = "lost"`. (`RR2` is unsigned, so restore bounds forgery to consistent states rather than eliminating it.)

## Host ABI & Platform Contracts

Declared in `pkgs/id/apps/ribbon-rush/app.toml` and verified against `game/Game.roc` and the host adapters (see the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md)):

- **Manifest & Routing:** `id = "ribbon-rush"`, `name = "Ribbon Rush"`, `version = "0.1.0"`, `primary_genre = "arcade"`, `genres = ["arcade", "action"]`, `[program]` `kind = "roc-world"` (`source = "program/"`), `[interfaces.web]` `mode = "adapter"` (`route = "/ribbon-rush"`), `wasm_bundle = "web/ribbon-rush-web.wasm"`.
- **Supported Platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio` (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions:** `purity = "impure"`, `permissions = ["time.tick"]`, matching `wants` at `game/Game.roc:104-108` (`RocCap.beat_subscription(active, tick_ms(m))` subscribing to `time.tick` at `600` / `420` / `300` ms only when `m.turns > 0 and m.phase == "in_progress" and !m.paused and !m.show_help`; 59 inline `expect` tests).
- **Adapter Bindings:** `program/main.roc` and `web/main.roc` export `program = Game.program`; `stdio/main.roc` exports `program = Inspect.stdio(Game.program)`.

Build and test commands (from repository root):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/ribbon-rush/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/ribbon-rush/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ribbon-rush/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/ribbon-rush/stdio/build.sh
```

### Manifest (`app.toml`) Audit

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, and build scripts (audited `2027-01-01T00:09:27Z`; zero drift):

| `app.toml` key                     | Declared value                                                                             | Verified source / script evidence                                                                                                                                  | Status |
| ---------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------ |
| `[app].id`                         | `"ribbon-rush"`                                                                            | `app_id = "ribbon-rush"` in [`game/Game.roc`](game/Game.roc) (`L1005`)                                                                                             | Match  |
| `[app].name`, `version`            | `"Ribbon Rush"`, `"0.1.0"`                                                                 | Title and manifest metadata match [`app.toml`](app.toml)                                                                                                           | Match  |
| `[app].primary_genre`, `genres`    | `"arcade"`, `["arcade", "action"]`                                                         | Three-stage arcade ribbon game in [`game/Game.roc`](game/Game.roc) (`59` inline `expect` checks)                                                                   | Match  |
| `[program]`                        | `kind = "roc-world"`, `source = "program/"`                                                | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:63,73`)                                                                        | Match  |
| `[interfaces.web]`                 | `mode = "adapter"`, `route = "/ribbon-rush"`                                               | [`web/main.roc`](web/main.roc) (`L10`) binds `Game.program`                                                                                                        | Match  |
| `[platforms].supported`            | `roc-world`, `roc-web-wasm`, `roc-stdio`                                                   | [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc) (`L12`, `Inspect.stdio(Game.program)`)                  | Match  |
| `[platforms]` surface & bundle     | `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/ribbon-rush-web.wasm"` | [`web/build.sh`](web/build.sh) (`L9`, delegates to `build-midway.sh`)                                                                                              | Match  |
| `[platforms]` purity & permissions | `purity = "impure"`, `permissions = ["time.tick"]`                                         | `wants` at [`game/Game.roc`](game/Game.roc) (`L104-108`) subscribes to `time.tick` when active (per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)) | Match  |
