# Burrow

A platform-agnostic Roc Dig-Dug class underground excavation puzzle game.
Stage 1 (`burrow/detour-to-exit`) runs on a 4x3 underground board where you clear 3 soil cells while routing around rock at `(3,1)` to unlock the exit at `(3,2)`; deeper cavern levels (`level >= 2`, entered via `next` or `deep`) add boulders, enemies, gems, lives, and per-turn cavern resolution.

## How to play

- **Goal:** dig the level's soil quota — or, in deep caverns, grab every buried gem — to unlock the exit (`x` locked, `X` open), then reach it. The view always shows a `GOAL:` line, live score, lives, air, dug quota, gems, foe count, and arcade grade (S/A/B/C/D by score pace for the depth), plus a feedback message for your last command (every refusal is a `NOTICE:` explaining why) and a `DANGER:` warning (boulder overhead, Fygar flame range, adjacent foe, low air).
- **Air clock:** every dig, walk, pump, or wait spends one turn of air (14 on stage 1; deep levels start at 79 and tighten to 45 by level 13). Running out costs a life and restarts the level; at zero lives the run is lost. Escaping pays a bonus plus points for leftover air, so fast clean runs score more.
- **Scoring:** soil 10, gem 100, popped Pooka 150 / Fygar 250, boulder crush 250 per foe, escape bonus 100 (stage 1) / 250 (deep) plus air bonus, and a descent bonus of `100 + 50 × level` for descending via `next` (it grows with depth instead of staying flat).
- **Escalation:** deeper levels require more soil (up to 30), field more boulders (up to 10) and foes (up to 10), and allow less air. Pookas chase through open tunnels; Fygars also tunnel through soil every third turn and breathe flame two cells sideways. Pump a foe three times to pop it (four from level 9, five from level 15); boulders wobble, then fall, crushing foes (or you). Death respawns you at the shaft with foes stunned and air topped up.
- **Win / lose / restart:** escaping a level is a win — `next` descends keeping seed, lives, and score. Game over is a loss — `next` starts a fresh run on the same seed, while `reset` retries the current level from the lives/score it started with, at most twice per level (no dropped setup, no gem or life farming). `deep` is only an entry point (stage 1 or after game over) — mid-run it refuses with a `NOTICE:` instead of dodging death or refilling lives. `hint` suggests a pump or a dig/move direction but is capped at 3 per level and costs 25 points; unpaid cost becomes hint debt repaid from the next points earned, so hints at score 0 are not free, and resetting neither refills hints nor erases debt. `help` (free) shows the glyph legend. Illegal and unknown commands explain themselves instead of silently refusing.

## Architecture & platforms

- Pure game logic: `game/Game.roc` (exported via `game/main.roc`)
- `roc-world` target: `program/main.roc` (`[program] kind = "roc-world"`, `source = "program/"`)
- `roc-web-wasm` target: `web/main.roc` (bundle: `web/burrow-web.wasm`, `[interfaces.web] mode = "adapter"`, route: `/burrow`)
- `roc-stdio` line target: `stdio/main.roc`
- Supported platforms (`app.toml`): `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Identity & genres (`app.toml`): `id = "burrow"`, `name = "Burrow"`, `version = "0.1.0"`, `primary_genre = "roguelike"`, `genres = ["roguelike", "adventure"]`
- Surface & manifest metadata: `default_surface = "screen"`, `line_mode = true`, `purity = "pure"`, `permissions = []` (108 inline `expect` checks in `game/Game.roc`)

## Controls & commands

Events with `pid == 0` are ignored. All other events are decoded as JSON first and otherwise parsed as text/key commands. The view declares state-aware `Buttons:` rows — digging: `Buttons: [Up] [Down] [Left] [Right] [Dig] [Pump]` / `Buttons: [Hint] [Wait] [Reset] [Help]` (plus `[Deep]` on stage 1); escaped: `Buttons: [Next] [Reset] [Hint] [Help]`; game over: `Buttons: [Next] [Reset] [Deep] [Hint] [Help]` — and every label works typed verbatim as a text command, case-insensitively; plain text input (text box / terminal) accepts the same commands.

- **JSON commands** (`game/Game.roc`): `kind` and `direction` are case-insensitive, and `direction` accepts `N|S|E|W` or `north|south|east|west|up|down|left|right` (omitted direction defaults to current `facing`):
  - `{"kind":"Dig","direction":"E"}` / `{"kind":"Walk","direction":"E"}` (aliases `Move`, `Go`)
  - `{"kind":"Pump","direction":"E"}` (alias `Fire`)
  - `{"kind":"NextLevel"}` (aliases `Next`, `Continue`; descends after escaping, new run after game over)
  - `{"kind":"DeepRun","seed":N}` (alias `Deep`; starts a deep cavern run at `level = 2`, `lives = 3`)
  - `{"kind":"Reset"}` (aliases `Restart`, `Retry`; retries the current level from its starting lives/score)
  - `{"kind":"Help"}` / `{"kind":"Hint"}` / `{"kind":"Wait"}`
- **Text & keyboard commands** (`game/Game.roc`, all case-insensitive): `up`/`north`/`w`/`k`/Up-arrow, `down`/`south`/`s`/`j`/Down-arrow, `right`/`east`/`e`/`d`/`l`/Right-arrow, `left`/`west`/`a`/`h`/Left-arrow (move or dig), `dig [dir]`, `walk|move|go [dir]`, `pump|fire [dir]` or `f`/`p`/`space`/Space (pump facing), `wait`/`z`/`.`, `hint`/`tip`, `help`/`?`/`commands`/`legend`, `next`/`next-level`/`continue` (`n` means north, as in `dig n`), `deep`/`deep-run`, and `reset`/`r`/`restart`/`retry`. JSON `kind` is canonicalised too (`next_level`, `NextLevel`, `NEXT` are one command). Digging into an open tunnel moves; bumping a foe, rock, soil, locked exit, or the cavern edge reports why and costs no turn.
- **Stdio session commands** (`stdio/main.roc`): `records` / `state` (returns `Game.program.records` JSON), `snapshot` (returns `Game.program.snapshot` JSON), `quit` / `exit`, plus line shortcuts (`dig N|S|E|W`, `walk N|S|E|W`, `pump [N|S|E|W]`, `next`, `deep`, `reset`); any other line is passed through to the game's text commands above.

## Protocol surface (`wants`, `records`, `snapshot`)

- `wants`: `"{}"` (`game/Game.roc:1637-1638`; pure, no host subscriptions or capability requests; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))
- `records`: JSON object containing `digger`, `soil`, `cleared_count`, `phase`, `outcome`, `run_schema` (`"id.run/v1"`), `seed`, `level`, `width`, `height`, `lives`, `score`, `gems_remaining`, `gems_collected`, `enemies_remaining`, `boulders_count`, `turn`, `action_count`, `persistence_hint` (`"auto_saved"`), `autosave_milestone`, `state_hash`, `graph_proposal`, `message` (last-command feedback), `air_remaining`, `exit_unlocked`, `grade`, `hint_debt`, `hints_used`, and `app_result` (`app_id: "burrow"`, `result_kind: "completion"`, `players: ["digger"]`, `score`, `outcome`, `leaderboard_eligible` — true only for checksum-verified states, see below — `summary`). `score` is the live arcade score on every level, stage 1 included.
- `snapshot` / `restore`: Version-2 lossless JSON (`"v": 2`, legacy v1 also accepted on restore) capturing full board, digger, boulders, enemies, gems, lives, score, turn, and action log state, plus appended `message`, `level_start_score`, `level_start_lives`, `hint_debt`, `hints_used`, `resets_used`, and a `check` checksum over the state. Older v1/v2 snapshots without the appended fields still restore and play (message defaults to empty, level-start lives/score default to the snapshot's lives/score, hint/reset counters default to 0, and a pre-air-clock turn count past the allowance is clamped to leave one turn of air), but only a snapshot whose `check` matches its contents restores as verified/leaderboard-eligible — edited or legacy saves are tamper-evident, not eligible. Restore also sanitises claims: a forged `escaped` phase that is not standing on the exit with the quota met restores as still digging, an empty gem list alone never unlocks the exit, duplicate soil/gems/boulders/enemies are deduped, and brackets are stripped from restored text so it cannot inject fake view buttons.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc check apps/burrow/game/main.roc
roc test apps/burrow/game/main.roc
python3 scripts/roc_app_census.py --check --app burrow
bash apps/burrow/program/build.sh
bash apps/burrow/web/build.sh
bash apps/burrow/stdio/build.sh
```

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) ([`#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol)).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (custom `{ init, update, view }` wrapper over `Game.State` and `lib.RocText`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).

## Scheduled CI coverage

Automated CI verification and scheduled checks for `pkgs/id/` apps are cataloged in [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) and enforced by [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml).
