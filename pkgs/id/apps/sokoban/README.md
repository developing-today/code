# Sokoban Episodes

A deterministic single-player warehouse puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26138).

Push every crate onto a goal. Walls block, crates can only be pushed (never
pulled), and only one crate moves at a time. Every step is a move; a step
that shoves a crate is also a push. When every crate sits on a goal the
episode is cleared and its best (fewest moves) is kept.

## Episodes and seeds

There are seven original episodes, from a three-step warm-up to a
twelve-push loft. `init(seed)` starts on episode `seed mod 7 + 1`;
`episode <k>` switches at any time and `new <seed>` starts over with no
best scores. Every episode is solvable; the tests replay a breadth-first
solution for each.

## Controls

| Surface     | Action                                                                                    |
| ----------- | ----------------------------------------------------------------------------------------- |
| stdio, text | `u`, `d`, `l`, `r` (or `up`, `down`, `left`, `right`); a run such as `uurd` steps in turn |
| stdio, text | `undo` takes back the last step; `restart` lays the episode out again                     |
| stdio, text | `episode <1-7>` switches episode; `new <seed>` starts over                                |
| stdio, text | `trace` toggles `id.replay-overlay/v1` JSON; `graph` toggles ID-graph op export           |
| web, world  | Click a cell next to the player to step there. Pointer `x` is the column and `y` the row. |

A run applies whole or not at all. Illegal commands (a step into a wall, a
push against a wall or another crate, nothing to undo, or a step after the
episode is cleared) leave the state unchanged. The view draws `#` walls,
`.` goals, `$` crates, `*` crates on goals and `@` or `+` for the player,
and warns when a crate is pressed into a corner off its goal, where it can
never move again.

## State and replay overlay export

`app.toml` (`id = "sokoban"`, `version = "0.1.0"`, route `/sokoban`) declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/sokoban-web.wasm"`, `purity = "pure"`, and `permissions = ["graph", "graph.read"]` (`game/Game.roc` returns `wants = |_model| "{}"` and contains 37 `expect` checks).
`snapshot` holds the seed and the history of every step, undo, restart and
episode change; `restore` replays it from the seed and restores a fresh
seed-zero game if any command does not apply or the board disagrees.
`records` shows the whole board, the counters, the deadlock flag, the
best scores, and adds:

- `replay_trace`: `id.replay-overlay/v1` multi-attempt trace compatible with
  `pkgs/id-explorer/player/replay-overlay.mjs` (splits attempts on `restart`
  and `episode <k>`, recording `spawn`/`move`/`push`/`undo`/`deadlock`/`cleared`
  frames and failure markers with `cause: "deadlock" | "restart" | "episode_change" | "in_progress"`).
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

Arcade flow (lane RR): live score (250 per crate parked + clear bonus shrinking with moves) in the view and `records.score`, a `[^][<][v][>] [Undo] [Restart] [Next]` button row for the default-controls deck, and `next` after a clear deals the next episode (wrapping to episode 1 after the campaign). `next` before a clear is illegal and leaves the state unchanged.
