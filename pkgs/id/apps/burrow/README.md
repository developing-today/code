# Burrow

A platform-agnostic Roc Dig-Dug class underground excavation puzzle game.
Stage 1 (`burrow/detour-to-exit`) runs on a 4x3 underground board where you clear 3 soil cells while routing around rock at `(3,1)` to unlock the exit at `(3,2)`; deeper cavern levels (`level >= 2`, entered via `next` or `deep`) add boulders, enemies, gems, lives, and per-turn cavern resolution.

## Architecture & platforms

- Pure game logic: `game/Game.roc` (exported via `game/main.roc`)
- `roc-world` target: `program/main.roc`
- `roc-web-wasm` target: `web/main.roc` (bundle: `web/burrow-web.wasm`, web adapter route: `/burrow`)
- `roc-stdio` line target: `stdio/main.roc`
- Supported platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Identity & genres (`app.toml`): `id = "burrow"`, `name = "Burrow"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`
- Surface & manifest metadata: `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (20 inline `expect` checks in `game/Game.roc`)

## Controls & commands

Events with `pid == 0` are ignored. All other events are decoded as JSON first and otherwise parsed as text/key commands:

- **JSON commands** (`game/Game.roc`):
  - `{"kind":"Dig","direction":"N|S|E|W"}` / `{"kind":"Walk","direction":"N|S|E|W"}`
  - `{"kind":"Pump","direction":"N|S|E|W"}` (optional `direction` defaults to current `facing`)
  - `{"kind":"NextLevel"}` (advances after `phase == "escaped"`)
  - `{"kind":"DeepRun","seed":N}` (starts a deep cavern run at `level = 2`, `lives = 3`)
  - `{"kind":"Reset"}` (resets the current stage or deep run)
- **Text & keyboard commands** (`game/Game.roc`): `w`/`k`/Up, `s`/`j`/Down, `d`/`l`/Right, `a`/`h`/Left (move or dig), `f`/`Space`/`p`/`pump` or `pump <dir>`, `dig <dir>`, `walk <dir>`, `next`/`n`, `deep`, and `reset`/`r`.
- **Stdio session commands** (`stdio/main.roc`): `records` / `state` (returns `Game.program.records` JSON), `snapshot` (returns `Game.program.snapshot` JSON), `quit` / `exit`, plus line shortcuts (`dig N|S|E|W`, `walk N|S|E|W`, `pump [N|S|E|W]`, `next`, `deep`, `reset`).

## Protocol surface (`wants`, `records`, `snapshot`)

- `wants`: `"{}"` (pure; no host subscriptions or capability requests)
- `records`: JSON object containing `digger`, `soil`, `cleared_count`, `phase`, `outcome`, `run_schema` (`"id.run/v1"`), `seed`, `level`, `width`, `height`, `lives`, `score`, `gems_remaining`, `gems_collected`, `enemies_remaining`, `boulders_count`, `turn`, `action_count`, `persistence_hint` (`"auto_saved"`), `autosave_milestone`, `state_hash`, `graph_proposal`, and `app_result` (`app_id: "burrow"`, `result_kind: "completion"`, `players: ["digger"]`, `score`, `outcome`, `leaderboard_eligible: true`, `summary`).
- `snapshot` / `restore`: Version-2 lossless JSON (`"v": 2`, legacy v1 also accepted on restore) capturing full board, digger, boulders, enemies, gems, lives, score, turn, and action log state.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/burrow/game/main.roc
bash apps/burrow/program/build.sh
bash apps/burrow/web/build.sh
bash apps/burrow/stdio/build.sh
```
