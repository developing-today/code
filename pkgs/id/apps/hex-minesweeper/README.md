# Hex Minesweeper

A deterministic single-player Minesweeper on a hexagonal board for
`roc-world`, `roc-web-wasm` and line-oriented `roc-stdio` (#26135).

Every cell has up to six neighbours. A revealed cell shows how many of
them hold mines; a cell with none opens all its neighbours too. Reveal
every safe cell to win. Revealing a mine loses. The view states the
`GOAL` and a `DANGER` line (frontier size, unflagged mines, over-flagging)
every turn, and illegal input leaves the board unchanged with a `Notice:`
explaining the rejection instead of failing silently.

## Manifest and capabilities

Declared in `app.toml`:

- `id`: `"hex-minesweeper"`, `name`: `"Hex Minesweeper"`, `version`: `"0.1.0"`, `primary_genre`: `"puzzle"`, `genres`: `["puzzle", "logic"]`
- `[program]`: `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]`: `mode = "adapter"`, `route = "/hex-minesweeper"`
- `supported`: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- `default_surface`: `"text"`, `line_mode`: `true`, `wasm_bundle`: `"web/hex-minesweeper-web.wasm"`
- `purity`: `"pure"`, `permissions`: `[]` (`wants` returns `"{}"`)

## Boards

The board is a hexagon with 4, 5 or 6 cells on a side (radius 3, 4 or 5):
37 cells with 6 mines, 61 with 10, or 91 with 16. `init(seed)` picks the
size from the seed. Mines are placed at the first reveal, from the seed
and that cell, and never on the first cell or its neighbours, so the first
reveal always opens an area. The same seed and first reveal always give
the same mines.

## Controls

Rows are numbered from 1 at the top, and cells from 1 at the left of each
row.

| Surface     | Action                                                                                                                                     |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| stdio, text | `reveal <row> <place>`, `flag <row> <place>` (toggles), `chord <row> <place>`; aliases `r`/`dig`/`open`, `f`/`mark`, `c`; case-insensitive |
| stdio, text | `Buttons: [Hint] [Next] [Reset] [Help]` - every label works exactly as typed in the text box / terminal, in any case                       |
| stdio, text | `hint` reveals one safe cell (frontier first), at most 3 per board at -100 pts each; `help` lists the commands                             |
| stdio, text | `next` after a win grows the radius, then adds 2 mines per win past radius 5 (cap 28 mines); after a loss it rematches the same danger     |
| stdio, text | `reset` keeps the radius and mine count but deals a fresh seed (no memorised-layout replay); `new <seed> [3\|4\|5]` starts a clean setup   |
| web, world  | Primary click reveals a hidden cell or chords a number; secondary click toggles a flag. Pointer `y` is the row and `x` the place, from 0.  |

Chording a revealed number whose adjacent flags equal it reveals its other
hidden neighbours. The view shows `#` for hidden cells, `F` for flags, a
digit or `.` for revealed cells, and after the end `*` for mines and `X`
for the one that went off. Illegal moves (out of range, malformed, unknown
command, wrong arity, no change, or any move after the end) leave the board
unchanged and set a rejection notice; `next` is locked with a notice until
the board is won or lost, and neither end is a dead end (`next`/`reset`
always deal a playable board). Score is 10 per safe cell plus a clear bonus
of 500 + 50 per escalation mine, minus 100 per hint.

## State

- `snapshot` emits JSON `{"version":1,"seed":...,"radius":...,"history":[...],"board":[...],"status":"..."}` holding the seed, radius, and move history with the board and status as checks. Additive fields appear only when they carry something: `extra` (escalation mines) with a `check` binding it to the rest of the state, and `notice` (rejection feedback). A plain board snapshots byte-identically to the legacy form, and hints are recorded as `"hint"` in the history so they cannot be edited out without breaking the board check.
- `restore` rebuilds the board from `seed`, `radius` and `extra`, replays `history` (legacy histories, including hint-as-reveal, still restore), and falls back to `init(0)` if any field is invalid, any move does not apply, the `check` disagrees, or the `board`/`status` checks disagree.
- `records` emits JSON with 9 top-level keys (`app_id`, `seed`, `radius`, `mines` (including escalation mines), `board`, `revealed`, `moves`, `status`, and `app_result` containing `app_id`, `result_kind: "completion"`, `players: ["player"]`, `outcome: "in_progress" | "won" | "lost"`, and `summary`). The board reflects what the player sees; mines appear only once the game has ended.

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` defines 30 inline `expect` tests):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hex-minesweeper/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hex-minesweeper/stdio/build.sh
node pkgs/id/apps/hex-minesweeper/test-web.mjs
```

Build outputs: `program/hex-minesweeper.wasm`, `web/hex-minesweeper-web.wasm`, and `stdio/hex-minesweeper-stdio`. All game rules live in `game/Game.roc`; the three entrypoints only expose it.

Arcade flow (lanes RR + WX): live score (10 per safe cell + clear bonus - hint costs), `GOAL`/`DANGER` lines, mines-left/safe-left/hints counts with an over-flagged warning, a verbatim `Buttons: [Hint] [Next] [Reset] [Help]` row whose labels work as typed (case-insensitive, with `r`/`f`/`c` aliases for the cell commands), rejection notices for every illegal input, capped/costly hints recorded as `"hint"` in the history, `next` escalating radius then mine count after a win and rematching after a loss, and `reset` preserving radius/mines on a fresh seed.

## Host ABI & Platform Contracts

`hex-minesweeper` targets three Roc platform bindings (`program/main.roc`, `web/main.roc`, `stdio/main.roc`) alongside adapter delivery declared in `app.toml` (`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `[interfaces.web] mode = "adapter"`, `route = "/hex-minesweeper"`, `wasm_bundle = "web/hex-minesweeper-web.wasm"`):

- **`roc-world`** (`program/main.roc` binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) -> `Game.program`, `game/Game.roc:52-62`): Implements the [`roc-world` Host ABI](../../examples/roc-world/ABI.md) for wasm32 host execution (`program/hex-minesweeper.wasm`) and multi-protocol text adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`).
- **`roc-web-wasm`** (`web/main.roc` binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) -> `Game.program`, `game/Game.roc:52-62`): Implements the [`roc-web-wasm` Host ABI](../../examples/roc-web-wasm/ABI.md) for browser WASM adapter delivery at `/hex-minesweeper`.
- [**`roc-stdio`**](../../examples/roc-stdio/README.md) (`stdio/main.roc` binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) -> `Game.stdio_program`, `game/Game.roc:63-68`): Exposes the line-mode native `x64musl` / `arm64musl` CLI entrypoint (`stdio/hex-minesweeper-stdio`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig).

### Capabilities & Wants Contract

- **Manifest declaration (`app.toml:22-23`)**: `purity = "pure"`, `permissions = []`.
- **Runtime `wants` (`game/Game.roc:562-563`)**: `wants = |_model| "{}"` emits an empty capability request object on every state per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol) (30 inline `expect` tests in `game/Game.roc`).
- **Audit status**: Pure manifest declaration and empty `wants` contract match across `app.toml` and Roc bindings with zero runtime ABI drift observed.

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/hex-minesweeper/app.toml`, `game/Game.roc` (942 lines, 30 inline `expect` checks at `L694-936`), and platform build scripts (`base_sha` `08636e07f4e2734429942eaf64f550aeecf36b23`, 0 code-level drift):

| Manifest field (`app.toml`)                 | Declared value                                                                                            | Verified source / artifact                                                                            |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| `[app] id`                                  | `"hex-minesweeper"`                                                                                       | `game/Game.roc:570,582` (`app_id = "hex-minesweeper"` in `records`)                                   |
| `[app] name` / `version`                    | `"Hex Minesweeper"` / `"0.1.0"`                                                                           | `game/Game.roc:551` (`HEX MINESWEEPER`) & manifest metadata                                           |
| `[app] primary_genre` / `genres`            | `"puzzle"` / `["puzzle", "logic"]`                                                                        | Hexagonal Minesweeper logic puzzle                                                                    |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`                                                                              | `program/main.roc` (`Game.program`, `game/Game.roc:62`) & `program/build.sh` (`hex-minesweeper.wasm`) |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/hex-minesweeper"`                                                                        | `web/main.roc` (`Game.program`), `web/build.sh`, & `test-web.mjs`                                     |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `program/main.roc`, `web/main.roc`, `stdio/main.roc` (`Game.stdio_program`)                           |
| `[platforms] default_surface` / `line_mode` | `"text"` / `true`                                                                                         | `game/Game.roc:559-560` (`layout`) & `stdio/build.sh` (`hex-minesweeper-stdio`)                       |
| `[platforms] wasm_bundle`                   | `"web/hex-minesweeper-web.wasm"`                                                                          | `web/build.sh` emits `hex-minesweeper-web.wasm`                                                       |
| `[platforms] purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `game/Game.roc:562-563` (`wants = \|_model\| "{}"`)                                                   |
