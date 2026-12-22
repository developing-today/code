# Pentomino Tiling (pentomino-tiling)

Pentomino tiling on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`. Cover a rectangle of sixty cells with all twelve pentominoes, each used exactly once. Pieces may be turned and flipped.

The app is pure (`purity = "pure"`, `permissions = []`): it reads no clock and no random source. Each puzzle's rectangle comes from the match seed and the puzzle number, so the same commands give the same puzzles on every platform. The host seed is normalized on `init` (`0` becomes `1`; non-zero seeds wrap modulo `1000000007`), and `new <seed>` accepts a positive integer (wrapped modulo `1000000007`; `0` or non-numeric input returns `ERROR: invalid_seed`).

## How a puzzle goes

1. The rectangle is 6 by 10, 5 by 12 or 4 by 15, chosen by the seed and the puzzle number.
2. The pieces are named F, I, L, N, P, T, U, V, W, X, Y and Z. `show <piece>` lists a piece's orientations, numbered from 0, as rows of `#` and `.` joined by slashes. A piece has one, two, four or eight orientations.
3. `place <piece> <orientation> <row> <col>` puts the top-left corner of that orientation's box on a cell. Rows and columns count from 0. A piece already on the board, a cell off the board or an overlap is refused.
4. `remove <piece>` takes a piece back to the tray, and `undo` takes back the piece placed last.
5. `hint` follows one known tiling of the rectangle, turned or flipped by the seed. It takes back the first placed piece that does not match that tiling, or else places the piece that covers the first empty cell. Hints are counted.
6. The rectangle is tiled when all twelve pieces are on it. Any tiling counts, not only the one hints follow. `next` deals the next puzzle, and the tally counts puzzles tiled and hints taken. Matches accept up to 5000 recorded moves (`ERROR: match_too_long`).

## What is shown

Views and records carry the board, the tray, the number of cells covered, the tally and the last 40 journal entries, never the tiling that hints follow. A snapshot is a JSON object (`"v": "PENTOMINO-1"`) carrying `seed`, `moves`, `viewer`, `steps`, and `last_msg`; `restore` replays the moves and falls back to `init(0)` (seed `1`, viewer `p1`) if the snapshot is malformed, exceeds 5000 moves, or fails to replay. The viewer may be `p1`, who places pieces, or `spectator`, who only watches.

## Commands

| Command                                     | Effect                                         |
| ------------------------------------------- | ---------------------------------------------- |
| `as p1|spectator`                           | Choose the viewer                              |
| `show <piece>`                              | List a piece's numbered orientations           |
| `place <piece> <orientation> <row> <col>`   | Put a piece on the board                       |
| `remove <piece>`                            | Take a piece back to the tray                  |
| `undo`                                      | Take back the piece placed last                |
| `hint`                                      | Fix one wrong piece or place one right piece   |
| `next`                                      | Deal the next puzzle once this one is tiled    |
| `new <seed>`                                | Start a new match                              |
| `help`, `quit`                              | Show the commands, or end the session          |

## Platforms and build

Declared in `app.toml`:

- Platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface: `default_surface = "semantic"`, `line_mode = true`, web route `/pentomino-tiling`, bundle `web/pentomino-tiling-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []`

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/pentomino-tiling/core/main.roc
bash apps/pentomino-tiling/program/build.sh
bash apps/pentomino-tiling/web/build.sh
bash apps/pentomino-tiling/stdio/build.sh
```
