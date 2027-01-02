# Maze Race

Race a solver ghost (`G`) through a seeded perfect maze. Collect every key (`k`), then stand on the door in the bottom-right corner before the ghost gets there. The door shows `D` while keys are missing and `E` once it is open.

The view carries `GOAL:` and `DANGER:` lines and a verbatim, state-aware `Buttons:` row — every label is a command the parser accepts exactly as typed (`Buttons: [up] [down] [left] [right] [hint] [level] [restart] [quit] [help]` before play, `[tick]` joining and `[level]` leaving once racing, `[next] [restart] [help]` after a win, `[restart] [help]` after a loss), so button-only play can win and lose. WASD, the arrow keys, and word/capital aliases (`Up`, `ArrowUp`, `W`, `↑`, …) also work and record as the same tape tokens; `help` explains the race in place, and unknown or extra-word commands (`up extra`) get a loud `ERROR` and change no race state.

The ghost starts with you in the top-left cell and walks the shortest route to each key in turn and then to the door, one cell every few beats; it never takes a wrong turn. Your first move (or wall-bump) starts the clock, one beat every 300 ms; `tick` waits one beat once racing. Every step and every bump costs a beat, so the ghost advances on your inputs as well as on the clock. The status lines show keys found, the beats until the ghost is home, score, bumps, hints and attempt — but never your optimal steps or slack: that solver information is only sold as a hint. `hint` buys one next step on an optimal route, clears on your next move or beat, is capped at three per seed, and costs escalating debt (50, then 100, then 150 points) that survives restart, quit, a loss and a snapshot; re-asking while a hint shows is free.

`level` before play (and before any hint) picks the level: Easy is 7 by 5 cells with one key and a ghost step every 3 beats, Normal 9 by 7 with two keys and a step every 2 beats, and Hard 11 by 9 with three keys and a step every beat. The maze is carved by a depth-first backtracker from the seed, so there is exactly one route between any two cells, and the same seed always gives the same maze, keys and ghost. `restart` is a new attempt on the same seed (−50 points each, hint debt kept; after a loss or `quit` it also eases one level, floor Easy), and `next` is earned only by winning: it deals the next seed (wrapping after 89) one level harder, cap Hard, with debt and attempts cleared. Seeds cannot be shopped and debt cannot be shed by restarting, quitting or restoring.

A win scores 1000 plus 10 for every step the ghost still had to go; otherwise each key found is worth 100. Every wall-bump costs 5 points, and hint debt and restart costs come off too, win or lose, floored at 0. The end banner grades the race S–F: S is a clean win, a debt-heavy win can fall to F, and a loss is D with every key, E with some, F with none or on a quit. Saves hold the seed, the level and every accepted input, beats included, at most 1200, and restore replays them — attempt count and hint debt ride on the tape as `r`/`!` prefix codes, so the format is unchanged and older saves restore as the same race (each legacy hint toggle now reads as one bought hint).

## Platforms & Capabilities

`app.toml` declares the runtime contract for `maze-race` (`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/maze-race"`; 35 inline `expect` checks in `game/Game.roc`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/maze-race-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`
- **Host capability subscription (`wants`, `game/Game.roc:401-402`, [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):** `game/Game.roc` calls `RocCap.beat_subscription(m.beat > 0 and m.phase == "in_progress", 300)`, subscribing to `time.tick:300` after the first move or bump while `m.phase == "in_progress"` (a pre-play hint does not start the clock).

Build each target from `pkgs/id` using `bash apps/maze-race/program/build.sh`, `bash apps/maze-race/web/build.sh`, and `bash apps/maze-race/stdio/build.sh`.

## Host ABI & Platform Contracts

This app implements the canonical host ABI contracts documented in
[`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and
[`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md):

- **Entrypoint & platform bindings:** `program/main.roc` (`line 10`) wires `Game.program` for `roc-world` ([`platform.roc`](../../examples/roc-world/platform.roc)), `web/main.roc` (`line 10`) wires `Game.program` for `roc-web-wasm` ([`platform.roc`](../../examples/roc-web-wasm/platform.roc), `web/maze-race-web.wasm`), and `stdio/main.roc` (`line 12`) wires `Inspect.stdio(Game.program)` for `roc-stdio` ([`README.md`](../../examples/roc-stdio/README.md), [`platform.roc`](../../examples/roc-stdio/platform.roc), [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)).
- **Manifest contract (`app.toml`):** `supported = ["roc-world", "roc-web-wasm", "roc-stdio"]`, `default_surface = "text"`, `line_mode = true`, `purity = "impure"`, `permissions = ["time.tick"]`.
- **Program hooks & capability subscription (`wants`, [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)):** `game/Game.roc` defines `wants = |m| RocCap.beat_subscription(m.beat > 0 and m.phase == "in_progress", 300)` (`lines 401-402`, subscribing to `time.tick:300` while racing and `"{}"` otherwise), plus `layout` (`lines 567-568`), `records` (`lines 570-571`), `snapshot` (`lines 596-597`), and `restore` (`lines 599-600`).

## Manifest (`app.toml`) Audit

Audited line-by-line on `2027-01-01T16:14:50Z` / `2027-01-01T10:14:50-06:00` (base `a3293598e282ba9dd13809d6f7d022fb8618bfd9`, model `Gemini` generic runtime name, seed `Gemini|2027-01-01T16:14:50Z`):

| Manifest section             | Declared value (`app.toml`)                                                                                               | Verified source alignment                                                                                                                                                                         |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "maze-race"`, `name = "Maze Race"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]` | Matches `records` (`game/Game.roc:570-571+`) and directory `pkgs/id/apps/maze-race/`.                                                                                                             |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                               | `program/main.roc:10` binds `Game.program` (`game/Game.roc:40-50`); `program/build.sh` delegates to `../../scripts/build-midway.sh`.                                                              |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/maze-race"`                                                                                | `web/main.roc:10` binds `Game.program` with `wasm_bundle = "web/maze-race-web.wasm"`; `web/build.sh` delegates to `../../scripts/build-midway.sh`.                                                |
| `[platforms]` (targets)      | `roc-world`, `roc-web-wasm`, `roc-stdio`; `default_surface = "text"`; `line_mode = true`                                  | `stdio/main.roc:12` binds `Inspect.stdio(Game.program)`; `stdio/build.sh` delegates to `../../scripts/build-midway.sh`. `game/Game.roc` has 800 lines and 35 inline `expect` checks (`L615-789`). |
| `[platforms]` (capabilities) | `purity = "impure"`, `permissions = ["time.tick"]`                                                                        | `wants =                                                                                                                                                                                          | m   | RocCap.beat_subscription(m.beat > 0 and m.phase == "in_progress", 300)` (`game/Game.roc:401-402`) matches `time.tick` with zero drift. |
