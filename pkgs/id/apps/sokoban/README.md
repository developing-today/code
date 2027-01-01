# Sokoban Episodes

A deterministic single-player warehouse puzzle for `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh` (#26138).

Push every crate onto a goal. Walls block, crates can only be pushed (never
pulled), and only one crate moves at a time. Every step is a move; a step
that shoves a crate is also a push. When every crate sits on a goal the
episode is cleared, graded S/A/B/C/D by moves and pushes against the
episode's par (the recorded solution), and its best (fewest moves) is kept.
`give up` loses the episode instead. Either way `next` advances to the next
episode, wrapping from the last back to the first. The view always shows a
`GOAL:` line with par and a `DANGER:` line: a crate hugging a wall off its
goal is flagged, and a crate cornered (or locked in a solid 2x2 block) off
its goal is deadlocked and can never move again.

## Episodes and seeds

There are seven original episodes, from a three-step warm-up to a
twelve-push loft. `init(seed)` starts on episode `seed mod 7 + 1`;
`episode <k>` switches at any time and `new <seed>` starts over with no
best scores. Every episode is solvable; the tests replay a breadth-first
solution for each.

## Controls

The view ends with a state-aware `Buttons: [...]` row — directions, Undo
(once there is a step to take back), Reset, Hint and Give Up while playing;
Undo/Reset/Give Up when deadlocked; Next/Reset after a clear or a loss.
Every button label works exactly as typed, in any case, with or without
its brackets (`[Give Up]`, `give up` and `GIVEUP` are the same command),
so the d-pad deck, text and terminal all speak one command set. Aliases
are canonicalised before they reach the history tape.

| Surface     | Action                                                                                                                                                       |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| buttons     | `[Up]` `[Left]` `[Down]` `[Right]` `[Undo]` `[Reset]` `[Hint]` `[Give Up]` `[Next]` (state-aware)                                                            |
| stdio, text | `u`/`d`/`l`/`r`, `up`/`down`/`left`/`right`, arrows (escape or `↑↓←→`), `^`/`<`/`v`/`>`; a run such as `uurd`, or direction words in a row, steps in turn    |
| stdio, text | WASD contributes `w`/`a`/`s` and vim `h`/`j`/`k`: legacy letters win their collisions, so `d` is down and `l` is left — use Right or `>` for right           |
| stdio, text | `undo` takes back the last step (one grade point each); `reset`/`restart` lays the same episode out again, keeping level, seed, best scores, hints and undos |
| stdio, text | `hint` (max 3 per episode, three grade points each) names the next solution step while you are on the known solution line, and says so when you are off it   |
| stdio, text | `give up` loses the episode; `next` (after a clear or a loss) advances, wrapping after episode 7                                                             |
| stdio, text | `episode <1-7>` switches episode; `new <seed>` starts over; `help` lists commands                                                                            |
| stdio, text | `trace` toggles `id.replay-overlay/v1` JSON; `graph` toggles ID-graph op export                                                                              |
| web, world  | Click a cell next to the player to step there. Pointer `x` is the column and `y` the row.                                                                    |

A run applies whole or not at all. Every refused command is free — board,
moves, pushes and history are unchanged — and the view's `Notice:` line
says why: a wall or crate blocking the step (and which step of a run
failed), nothing to undo, hints exhausted, Next still locked, extra words,
an unknown command, a click too far away, or a step after the episode was
cleared or lost. The view draws `#` walls, `.` goals, `$` crates, `*`
crates on goals and `@` or `+` for the player.

## State and replay overlay export

`app.toml` (`id = "sokoban"`, `name = "Sokoban Episodes"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at route `/sokoban`) declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sokoban-web.wasm"`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]` (`game/Game.roc:832-833` returns `wants = |_model| "{}"` and contains 56 `expect` checks).
`snapshot` holds the seed and the canonical history of every step, undo,
restart, hint, give-up, next and episode change; `restore` replays it from
the seed and restores a fresh seed-zero game if any command does not apply
or a checked field disagrees with the replay. `pushes`, `hints`, `undos`
and `lost` are additive version-1 fields, so a legacy snapshot without them
still restores, while one that carries them must agree with the replay. `snapshot` (`game/Game.roc:938-939`) wraps `snapshot_body` with
`HistorySave.with_note(..., "notice", model.notice)` and `restore`
(`game/Game.roc:941-942`) restores the note via `HistorySave.keep_note`, so
the `notice` line rides along across world host restores (older snapshots
without `notice` still restore as before, while `snapshot_body` itself
omits `notice`). `records` shows the whole board, the counters, par, grade,
hints, undos, the deadlock and lost flags, the notice, the best scores,
and adds:

- `replay_trace`: `id.replay-overlay/v1` multi-attempt trace compatible with
  `pkgs/id-explorer/player/replay-overlay.mjs` (splits attempts on `restart`,
  `next` and `episode <k>`, recording `spawn`/`move`/`push`/`undo`/`hint`/`gave_up`/`deadlock`/`cleared`
  frames and failure markers with `cause: "deadlock" | "giveup" | "restart" | "episode_change" | "in_progress"`).
- `graph_records`: `{"operations":[...]}` proposal produced by `Graph.plan`
  wrapping the trace document, metadata properties, and `produced_by` link.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/sokoban/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/sokoban/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sokoban/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/sokoban/stdio/build.sh
node pkgs/id/apps/sokoban/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.

Buttons: [Up] [Left] [Down] [Right] [Reset] [Hint] [Give Up] (state-aware: Undo appears after a move, Next/Reset after a clear or loss). Labels work as typed; u/d/l/r runs, WASD W/A/S, vim H/J/K, arrows and click work; episode/trace/graph/new stay available; ~ pops out the terminal.

## Host ABI & Platform Contract

`sokoban` shares its deterministic warehouse-puzzle logic in `game/Game.roc` across three Roc platform ABIs while declaring all eight supported platforms (`roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) in `app.toml` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sokoban-web.wasm"`, `purity = "pure"`, `permissions = ["graph", "graph.read"]`):

- **Plaza Wasm32 (`roc-world`)**: `program/main.roc` binds `../../examples/roc-world/platform.roc` (`Game.program`) and exports the 8-callback `plaza_*` ABI (`plaza_init`, `plaza_update`, `plaza_view`, `plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`, `plaza_restore`) documented in [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
- **Browser Wasm32 (`roc-web-wasm`)**: `web/main.roc` binds `../../examples/roc-web-wasm/platform.roc` (`Game.program`) and exports the 8-callback `web_*` ABI (`web_init`, `web_update`, `web_view`, `web_layout`, `web_records`, `web_wants`, `web_snapshot`, `web_restore`) documented in [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
- **Native `x64musl` stdio (`roc-stdio`)**: `stdio/main.roc` binds `../../examples/roc-stdio/platform.roc` (`Game.stdio_program`) and implements the 3-callback `roc_init` / `roc_update` / `roc_view` ABI hosted by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities (`wants`)**: `game/Game.roc` declares `wants = |_model| "{}"` (pure world program; `app.toml` declares `purity = "pure"` and `permissions = ["graph", "graph.read"]` for optional `id-graph` `graph_records` export).

## Manifest Drift Audit (`app.toml`)

Line-by-line verification of [`app.toml`](app.toml) against [`game/Game.roc`](game/Game.roc), platform entrypoints, build scripts, and host ABI contracts at `origin/main` (`d8bcc0c5daf9`):

| Manifest Field                              | Declared Value                                                                                            | Verified Source / Contract                                                                                                                                                                               |
| :------------------------------------------ | :-------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `[app].id` / `name` / `version`             | `sokoban` / `Sokoban Episodes` / `0.1.0`                                                                  | [`app.toml`](app.toml) (`primary_genre = "puzzle"`, `genres`: `puzzle`, `logic`)                                                                                                                         |
| `[program].kind` / `source`                 | `roc-world` / `program/`                                                                                  | [`program/main.roc`](program/main.roc), [`program/build.sh`](program/build.sh) (`program/sokoban.wasm`), [`roc-world/ABI.md`](../../examples/roc-world/ABI.md)                                           |
| `[interfaces.web].mode` / `route`           | `adapter` / `/sokoban`                                                                                    | [`web/main.roc`](web/main.roc), [`web/build.sh`](web/build.sh) (`web/sokoban-web.wasm`), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)                                                     |
| `[platforms].supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | 8 supported platforms; standalone CLI via [`stdio/main.roc`](stdio/main.roc) and [`stdio/build.sh`](stdio/build.sh) (`stdio/sokoban-stdio`), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md) |
| `[platforms].default_surface` / `line_mode` | `text` / `true`                                                                                           | Matches [`app.toml`](app.toml) and `roc-world` / `roc-stdio` adapters                                                                                                                                    |
| `[platforms].purity` / `permissions`        | `pure` / `["graph", "graph.read"]`                                                                        | `game/Game.roc:832-833` returns `wants =                                                                                                                                                                 | _model | "{}"`unconditionally (0 host capability requests), contrasting with`app.toml:23` `permissions = ["graph", "graph.read"]`paired with`purity = "pure"`(flagged in`EXPOSITION.md`&`PROPOSED_ISSUES.md`) per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol) |
| Inline `expect` coverage                    | `56` inline `expect` checks in `game/Game.roc:986-1281`                                                   | Verified statically against [`game/main.roc`](game/main.roc); **1 flagged purity/permissions discrepancy** (`purity = "pure"` with `permissions = ["graph", "graph.read"]` vs `wants = "{}"`)            |

### Records JSON Schema (`game/Game.roc:837-886`)

`records` emits 25 top-level keys (`game/Game.roc:848-883`): `app_id` (`"sokoban"`), `seed`, `episode` (`1..=7`), `episodes` (`7`), `name`, `rows` (string array), `width`, `height`, `moves`, `pushes`, `on_goals`, `crates`, `deadlock` (bool), `lost` (bool), `hints`, `undos`, `par_moves`, `par_pushes`, `grade` (string, `""` until won), `notice`, `best` (number array), `won` (bool), `replay_trace` (`id.replay-overlay/v1` object), `graph_records` (`{"operations":[...]}` object), and `app_result` (`app_id: "sokoban"`, `result_kind: "completion"`, `players: ["player"]`, `outcome: "in_progress" | "won" | "lost"`, `summary`).
