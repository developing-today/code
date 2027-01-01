# River Crossing

Hop your frog (`Y`) from the bottom bank across three lanes of traffic, rest on the middle bank, then ride logs (`=`) and turtles (`o`) over the river into one of the three bays (`_`) on the far bank. Fill all three bays to win; lose all three lives and the run is over. The view always shows `GOAL:`, `DANGER:` and `SCORE:` lines (net points after hint debt, grade S/A/B/C/D/F, lives, homes, clock, hints left) plus a legend.

## Controls

The view declares a state-aware button row listing exactly the commands accepted right now (no dead `[Next]` before a win, no `[Wait]`/`[Down]` on the start bank, no hop into a wall, no `[Hint]` once hints run out), and every label works verbatim as a typed command (brackets stripped, case-insensitive), in the text box and the terminal alike. For example, at the start, after a hop, on a win and on a loss:

```
Buttons: [Up] [Left] [Right] [Level] [Hint] [Help]
Buttons: [Up] [Down] [Left] [Right] [Wait] [Hint] [Retry] [Help]
Buttons: [Next] [Retry] [Help]
Buttons: [Retry] [Level] [Help]
```

- `[Up]`/`[Down]`/`[Left]`/`[Right]` hop one square. Aliases: `WASD` (either case), `north`/`south`/`east`/`west`, `n`/`j`/`h`/`l`/`k`.
- `[Wait]` (or `tick` in the terminal) lets the lanes slide one beat.
- `[Level]` cycles Easy (slower lanes), Normal and Hard (faster lanes) before your first hop, never below the seed's floor (see below); `easy`/`normal`/`hard` pick directly, `V` also cycles. Once hopping starts the level is locked. After a loss, `[Level]` instead eases the seed one level and restarts it.
- `[Hint]` suggests a move for the current board: at most 3 per seed, each costing 25 points of debt against the net score. The cap and debt survive `[Retry]`, easing and save/restore; only an earned `[Next]` clears them. `[Help]` lists the controls. Neither starts the clock.
- `[Retry]` (or `reset`/`restart`) restarts the same seed at the same level. `[Next]` is only earned by a win: it deals the next seed one level harder (Hard stays Hard) and sets that level as the new seed's floor, so the escalation cannot be cycled away before hopping.
- Junk input, empty input, wall hops and commands that are not available right now are loud `ERROR:` notices that change nothing else.

## Mechanics

Every lane slides one column every few beats, cars (`C`) on the road and logs and turtles on the river. While you stand on a log or turtle you ride with it. Turtles dive for three beats in every twelve, and the view warns before and during a dive and when the clock runs low. Water (`~`), a diving turtle, a car, riding off the edge, a hedge (`#`), a filled bay (`@`) or letting the clock run out costs one of three lives.

Each crossing's clock shrinks as bays fill: 40 beats, then 35, then 30, so every home makes the next crossing tighter. Each new row reached on a crossing earns 10 points, paid once per bay — dying does not reset it, so hopping up and dying on purpose cannot farm points or extra lives. A bay earns 50 plus 2 per beat left on the clock, and 150 more if the bonus fly (`!`) is in it. The fly moves to another bay every 20 beats. Winning adds 100 per life left and shows your grade (S ≥1200, A ≥900, B ≥600, C ≥300, D ≥150, else F, on net points); every 500 gross points earns an extra life (max five). Points scale with level — Easy half, Normal full, Hard half again — so dropping a level cannot farm the same grade more safely. Lane positions, dives and the fly are pure functions of the beat count and the seed, so the same inputs always replay the same way. Saves replay at most 600 inputs, beats included, in the `RC1` tape format (word commands are recorded as their canonical tape keys); hint count and level floor ride in an additive `|c<code>` suffix, absent (byte-identical to legacy saves) at the default, and forged suffixes or floors restore to a fresh game. Your first hop starts the clock.

## Platforms and manifest

Declared in `app.toml` (`id = "river-crossing"`, `name = "River Crossing"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/river-crossing`):

- **Supported platforms:** `roc-world` (`program/main.roc`), `roc-web-wasm` (`web/main.roc`, bundle `web/river-crossing-web.wasm`), `roc-stdio` (`stdio/main.roc`)
- **Surface & execution:** `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`
- **Capabilities & checks:** `game/Game.roc:382` `wants` delegates to `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 500)` (`time.tick:500` while a crossing is active, `{"v":1,"subscribe":[],"requests":[]}` otherwise) and defines 64 `expect` checks

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/river-crossing/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/river-crossing/stdio/build.sh
```

## Host ABI & Platform Contracts

Follows the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) and [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md):

- **`program/main.roc` (`roc-world`):** Binds `../../../examples/roc-world/platform.roc` with `program = Game.program` (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`; `game/Game.roc:42`).
- **`web/main.roc` (`roc-web-wasm`):** Binds `../../../examples/roc-web-wasm/platform.roc` with `program = Game.program`; built by `web/build.sh` to `web/river-crossing-web.wasm`, matching `app.toml` `wasm_bundle`.
- **`stdio/main.roc` (`roc-stdio`):** Binds `../../../examples/roc-stdio/platform.roc` and `../../../packages/id-midway-kit/package.roc` with `program = Inspect.stdio(Game.program)`.
- **ABI Callbacks & Capabilities:** `wants` (`game/Game.roc:382`) calls `RocCap.beat_subscription(m.path != "" and m.phase == "in_progress", 500)` (`time.tick:500` while a crossing is active), matching `app.toml` `purity = "impure"` and `permissions = ["time.tick"]`; `layout` (`game/Game.roc:440`) delegates to `view(m)`; `records` (`game/Game.roc:443`), `snapshot` (`game/Game.roc:470`), and `restore` (`game/Game.roc:492`) implement the completion record and `RC1` tape hooks.

## Manifest Drift & Census Verification

- **Manifest & source alignment:** Audited line-by-line against [`app.toml`](app.toml) (`id = "river-crossing"`, `name = "River Crossing"`, `version = "0.1.0"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/river-crossing-web.wasm"`, `purity = "impure"`, `permissions = ["time.tick"]`), `game/Game.roc` (`program` at `L32-42`, `wants` at `L381-382` subscribing to `time.tick:500` via `RocCap.beat_subscription`, `layout` at `L439-440`, `records` at `L442-443`, `snapshot` at `L469-470`, `restore` at `L491-492`, and 64 inline `expect` checks), and `program/` / `web/` / `stdio/` build scripts.
- **Census & scheduled CI:** Verify with `python3 pkgs/id/scripts/roc_app_census.py` (see [`roc_app_census.py`](../../scripts/roc_app_census.py)) inside `nix develop ./pkgs/id`; scheduled CI coverage runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (see [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and [Patch-Series Exchange Contract](../../../../doc/living/patch-series-exchange.md)).

## Manifest (`app.toml`) Audit

Line-by-line parity check of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc) (662 lines, 64 inline `expect` checks at `L515-651`), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and build wrappers on `2027-01-01T12:14:23Z` (`origin/main` `f88a814b31ea`, producer `Gemini`):

| Manifest Key                                | Declared Value (`app.toml`)                          | Verified Source / Contract                                                                                   | Status |
| ------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | ------ |
| `[app].id` / `name` / `version`             | `"river-crossing"` / `"River Crossing"` / `"0.1.0"`  | `app.toml:2-4`, `README.md` title                                                                            | Match  |
| `[app].primary_genre` / `genres`            | `"puzzle"` / `["puzzle", "logic"]`                   | `app.toml:6-7`                                                                                               | Match  |
| `[program].kind` / `source`                 | `"roc-world"` / `"program/"`                         | `app.toml:10-11`, `program/main.roc:10` binds `Game.program` (`game/Game.roc:42`), `program/build.sh:9`      | Match  |
| `[interfaces.web].mode` / `route`           | `"adapter"` / `"/river-crossing"`                    | `app.toml:14-15`, `web/main.roc:10` (`Game.program`)                                                         | Match  |
| `[platforms].supported`                     | 3 targets (`roc-world`, `roc-web-wasm`, `roc-stdio`) | `app.toml:18`, `program/main.roc:10`, `web/main.roc:10`, `stdio/main.roc:12` (`Inspect.stdio(Game.program)`) | Match  |
| `[platforms].default_surface` / `line_mode` | `"text"` / `true`                                    | `app.toml:19-20`, `stdio/build.sh:9`                                                                         | Match  |
| `[platforms].wasm_bundle`                   | `"web/river-crossing-web.wasm"`                      | `app.toml:21`, `web/build.sh:9` (`pkgs/id/scripts/build-midway.sh`)                                          | Match  |
| `[platforms].purity` / `permissions`        | `"impure"` / `["time.tick"]`                         | `app.toml:22-23`, `RocCap.beat_subscription` (`game/Game.roc:381-382`)                                       | Match  |
