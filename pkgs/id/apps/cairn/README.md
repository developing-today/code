# Cairn

A deterministic two-player hotseat game about height and control on a 4 by 4 board for Plaza on `roc-world`, `roc-web-wasm`, and line-oriented `roc-stdio`. Share the cursor and take six turns each. X starts. The board shows the top colour and height of every cairn. A height-three summit is permanent.

## Controls

- **WASD** (`w`, `a`, `s`, `d`) moves the shared cursor one square per key.
- **X** (`x`) adds one stone to empty land or your own pile. To take an opponent's pile, use **X** with a friendly neighbour at least as high as the target. Only horizontal or vertical neighbours count. The new stone gives you the entire stack.
- **Z** (`z`) adds two stones at once. Each side can do this once on an empty square or their own single stone. Doubles cannot capture.
- Send `reset` to start a new match. Each host sends one lower-case command per event; `update` ignores `pid == 0`, ignores non-`reset` commands after 12 moves, and `init` ignores the seed.

## Scoring

You score the height of every pile you control. The tallest **total** in each row and column earns two more points. Markers on the right and bottom show who holds each line. Tied lines pay neither player. The higher score after twelve turns wins. Equal scores draw.

Try `zsxwxsxwdxsaxwdxsxwxsxwdxsax` for a complete match. X earns 11 and O earns 8.

## Manifest, wants, records, and snapshots

- **Manifest & wants:** `app.toml` declares `roc-world` (`program/`), `roc-web-wasm` (adapter route `/cairn`, bundle `web/cairn-web.wasm`), and `roc-stdio` with `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, and `permissions = []`. `wants` returns `"{}"`.
- **Records:** `records` emits JSON with `board` (16 cell labels `".."` or `"<owner><height>"`), `plays`, `x_score`, `o_score`, and `app_result` (`app_id: "cairn"`, `result_kind: "match"`, `players: ["X", "O"]`, `outcome: "in_progress" | "X" | "O" | "draw"`, `summary`).
- **Snapshots:** `snapshot` emits a 3 to 15 byte ASCII string prefixed with `C1`, followed by the encoded cursor (`A`–`P`) and up to 12 legal moves (`A`–`P` for single placements in row-major order, `a`–`p` for doubles). `restore` replays the moves and checks exact round-trip equality, falling back to `init(0)` on invalid snapshots.

## Build and test

All rules, views, and 14 inline `expect` tests live in `game/Game.roc`. The `{program,web,stdio}/build.sh` scripts take no arguments and delegate to `pkgs/id/scripts/build-midway.sh`. From the repository root:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cairn/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cairn/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cairn/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cairn/stdio/build.sh
```
