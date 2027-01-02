# Compass Flip

Place one disc to surround a continuous line of rival discs between it and your own color. Diagonals count. A bracket can contain two or three rival colors. Every bracketed line flips at once. Only legal moves are selectable. If you have none, your turn passes automatically.

Play ends when no seat can move. Each disc scores one point. The highest total wins and a shared lead draws. Easy chooses a legal move using the seed and turn. Normal maximizes immediate flips, while Hard prizes corners and edges and avoids giving away free corners. Corners never flip back, so a move beside an empty corner can hand it to a rival — the view warns when the selected move does that.

The seed rotates the opening by quarter-turns, so a new seed deals a genuinely different board. Your final score is A's discs minus 2 per assist (each Hint, Undo and Auto), graded S/A/B/C/D; the tally is part of the match and cannot be refunded by undoing or restoring. A decided match cannot be undone.

## Controls

Four seats share a board; A is you. The view always shows `GOAL:` and `DANGER:` lines and a state-aware `Buttons: [...]` row listing exactly the commands that work right now — setup shows `[Left] [Right] [Play] [Hint] [Auto] [Humans] [Level] [Reset] [Help]`, a CPU turn shows `[Cpu] [Undo] [Reset] [Help]`, and a finished match shows `[Next] [Reset] [Help]`. Type a button label (brackets and capitals optional, e.g. `[PLAY]`, `play`, `x`) or its key: A/D or Left/Right cycle legal moves, X/Enter/Space plays the selection (its flip count is shown), Hint points at the Hard-rated move, Auto lets the computer play this human turn, Undo takes back the last turn, and Cpu advances a computer turn on hosts without automatic play. Before the first move, Humans (U) cycles one through four humans (A first, then B, C, D) and Level (V) cycles the computer level; after that setup is locked. Every rejected command explains itself in a `Notice:` line instead of failing silently, and `help` restates the goal.

`reset` (rematch) replays the same seed and round, preserving humans and level. After a match, `next` starts the next round: seed + 1 deals a rotated board, humans are preserved, and the CPU level steps up one (capped at Hard).

The pure Roc world drives the browser, program and stdio hosts. Snapshots store settings, the cursor and an ordered list of legal move indices; the legacy F1 tape is unchanged for a round-1 match with no assists, and an additive F2 tape carries round and the assist tally otherwise. Restore replays those moves and checks that the snapshot is canonical, so forged boards or tallies are rejected. Invalid data starts a fresh game.

## Platforms and build

Declared in `app.toml` (`id = "compass-flip"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/compass-flip"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/compass-flip-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `"{}"` from `wants`)
- **Tests:** 12 inline `expect` tests in `game/Game.roc` (`roc test game/main.roc`), including full win and lose playthroughs

From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/compass-flip/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/compass-flip/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compass-flip/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/compass-flip/stdio/build.sh
```

Lane SF: `[<] [>] [Play] [Hint] [Auto] [Undo]` button row (left/right/enter/space aliases), hint points at the Hard-rated move, undo replays all but the last turn, `[Next]` after a match deals seed+1 keeping humans/level, reset keeps humans/level, selected-move flip count shown.

## Host ABI & Platform Contracts

- **World (`program/main.roc`)**: binds
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  (`Game.program`) targeting the Wasm32 8-callback Plaza ABI v1 (`plaza_*`, v1)
  specified in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Web (`web/main.roc`)**: binds
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  (`Game.program`) targeting the Web Wasm ABI v1 (`web_*`, v1) specified in
  [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Stdio (`stdio/main.roc`)**: binds
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc)
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` and `arm64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & Wants (`WANTS_PROTOCOL.md`)**: `game/Game.roc` exports the
  8-field `program` record (`init`, `update`, `view`, `layout`, `records`,
  `wants`, `snapshot`, `restore`) with `wants = |_m| "{}"` (lines 25, 395),
  matching `purity = "pure"` and `permissions = []` in `app.toml` per
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  (verified by 12 inline `expect` tests in `game/Game.roc`).

## Scheduled CI & Fleet Registry

Recurring `pkgs/id` verification schedules are tracked in the repository
[fleet schedule registry](../../../../doc/fleet-schedule-registry.md):

- [id-roc-game.yml](../../../../.github/workflows/id-roc-game.yml): scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../.github/workflows/id-check.yml): scheduled daily at `41 8 * * *` (UTC).

### Manifest (`app.toml`) Audit

Audited line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), [`program/main.roc`](program/main.roc), [`web/main.roc`](web/main.roc), [`stdio/main.roc`](stdio/main.roc), and host ABI docs on `2027-01-01T00:22:40Z` (`origin/main` `68629b9228fe`, producer `Gemini`, 0 code-level drift):

| Manifest section             | Declared value (`app.toml`)                                                                                                                                                                                          | Verified source / contract alignment                                                                                                                                                                                                                                |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app]`                      | `id = "compass-flip"`, `name = "Compass Flip"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`                                                                                      | Matches `records` `"app_id":"compass-flip"` (`game/Game.roc:402`) and directory `pkgs/id/apps/compass-flip/`.                                                                                                                                                       |
| `[program]`                  | `kind = "roc-world"`, `source = "program/"`                                                                                                                                                                          | [`program/main.roc`](program/main.roc) (`L10`) binds `Game.program` (`game/Game.roc:25`) to [`roc-world`](../../examples/roc-world/platform.roc); [`program/build.sh`](program/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).           |
| `[interfaces.web]`           | `mode = "adapter"`, `route = "/compass-flip"`                                                                                                                                                                        | [`web/main.roc`](web/main.roc) (`L17`) binds `Game.program` to [`roc-web-wasm`](../../examples/roc-web-wasm/platform.roc); [`web/build.sh`](web/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh).                                          |
| `[platforms]` (targets)      | 8 platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`), `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/compass-flip-web.wasm"` | [`stdio/main.roc`](stdio/main.roc) (`L12`) binds `Inspect.stdio(Game.program)` via `id-midway-kit`; [`stdio/build.sh`](stdio/build.sh) delegates to [`build-midway.sh`](../../scripts/build-midway.sh). `game/Game.roc` has 12 inline `expect` checks (`L462-625`). |
| `[platforms]` (capabilities) | `purity = "pure"`, `permissions = []`                                                                                                                                                                                | `wants = \|_m\| "{}"` (`game/Game.roc:394-395`) declares no host subscriptions or requests, conforming to [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).                                                                                            |
