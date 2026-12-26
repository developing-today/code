# Tidal Abbey

Carry three pearls out of a drowned abbey before high tide. Each bell lifts a chamber out of the sea and lowers the water level by one (from `3` down to `0`). The tide returns after 144 turns. Only moves and actions that change the game cost a turn. Reaching the last arch on turn 144 still wins.

Move **@** with lowercase `w`, `a`, `s`, `d`. Stand on **B** and send `x` to ring it. The bell becomes **b** and the deep water **~** turns into a walkable causeway **=**. Pick up the pearl **\*** by walking over it, then step through **>**. Each arch requires both the bell and the pearl.

- **Salt Court** starts with a bell above the entrance passage. Try `d d w w x`, then head south to the new crossing.
- **Cloister** introduces a floor switch **o**. Each visit swaps every shut gate **+** with an open gate **-**. Look northwest before setting out for the bell.
- **Sea Spire** has two switches. The gate to the pearl and the gate to the arch open on opposite beats.

Send `z` to return to the current chamber's entrance or its rung bell. You keep collected pearls and the lower water level. Recall resets the gates to their starting positions in the first two rooms. In the spire, recall to the bell leaves the gate to the pearl open. Send `reset` to begin a new run. Inputs are case-sensitive lowercase strings (`w`, `a`, `s`, `d`, `x`, `z`, `reset`); once won or at high tide (`144` turns), all inputs except `reset` are ignored.

## State, Records, and Snapshots

- **Snapshots:** `snapshot` emits `TA1<tape>` (3-byte version prefix `TA1` plus up to 144 accepted single-byte command characters; max 147 bytes). `restore` replays the tape from `init(0)` and falls back to `init(0)` on unknown versions, blocked/no-op commands, or trailing inputs after a win or high tide (canonical `snapshot(candidate) == text` check). All seeds use the same map; waiting costs nothing.
- **Records & Wants:** `records` emits JSON with `room`, `water`, `bells`, `pearls`, `turns`, and an `app_result` object (`app_id: "tidal-abbey"`, `result_kind: "completion"`, `players: ["keeper"]`, `score`, `outcome` in `"in_progress" | "won" | "lost"`, `summary`). `wants` returns `{}`.

## Platforms, Build, and Test

Declared in `app.toml` (`id = "tidal-abbey"`, `name = "Tidal Abbey"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, route `/tidal-abbey`, `wasm_bundle = "web/tidal-abbey-web.wasm"`, `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`; 22 inline `expect` checks in `game/Game.roc`):

| Platform       | Entrypoint         | Build script            | Output                     |
| -------------- | ------------------ | ----------------------- | -------------------------- |
| `roc-world`    | `program/main.roc` | `bash program/build.sh` | `program/tidal-abbey.wasm` |
| `roc-web-wasm` | `web/main.roc`     | `bash web/build.sh`     | `web/tidal-abbey-web.wasm` |
| `roc-stdio`    | `stdio/main.roc`   | `bash stdio/build.sh`   | `stdio/tidal-abbey-stdio`  |

All three build scripts delegate to `../../scripts/build-midway.sh`. In `roc-stdio`, sending `records` switches the view to print the JSON `records` output instead of the text grid. Run unit tests with:

```sh
(source ../../examples/roc-toolchain.sh && "$ROC" test game/Game.roc)
```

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
  (`Inspect.stdio(Game.program)`) targeting the native `x64musl` 3-callback stdio platform
  (`roc_init`, `roc_update`, `roc_view`), driven by
  [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
