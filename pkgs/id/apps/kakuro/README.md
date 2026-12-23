# Kakuro (kakuro)

Kakuro cross-sum puzzles on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`). Black clue cells give the sum of the white run to their right and the white run below them. Fill every white cell with a digit from 1 to 9 so that each run adds up to its clue and no digit appears twice in one run.

The app is pure (`purity = "pure"`, `permissions = []`, `wants` returns `"{}"`): it reads no clock and no random source. Each puzzle's grid and digits come from the match seed and the puzzle number, so the same commands give the same puzzles on every platform. `init(seed)` normalizes seed `0` to `1` and reduces positive seeds modulo `1000000007`; `new <seed>` requires `seed >= 1` (`ERROR: invalid_seed` otherwise).

## How a puzzle goes

1. A puzzle is a 6 by 6 or 7 by 7 grid. Every white cell sits in one across run and one down run of two cells or more.
2. Rows and columns count from 0 at the top-left clue corner, so white cells start at row 1 and column 1. A clue cell shows its down sum, a backslash, then its across sum.
3. `set <row> <col> <digit>` fills a cell and `clear <row> <col>` empties it. `mark <row> <col> <digits>` toggles pencil marks on an empty cell; filling the cell clears them.
4. `check` counts the runs that are full and right, and names each run that repeats a digit or is full with the wrong sum.
5. `hint` fills the first empty or wrong cell and is counted in the tally.
6. The puzzle is solved when every run is full and right. Any filling that meets every clue counts, not only the one the puzzle was dealt from.
7. `next` deals the next puzzle once one is solved. The tally counts puzzles solved and hints taken.

## Hidden information, records, and snapshots

The puzzle's own solution digits are never shown. The viewer may be `p1`, who solves, or `spectator`, who only watches.

- **Records:** `records` emits JSON with `app_id`, `viewer`, `puzzle`, `phase`, `width`, `height`, `shape`, `clues`, `entries`, `marks`, `solved`, `hints`, `journal`, `steps`, `last_msg`, and `app_result` (`app_id: "kakuro"`, `result_kind: "puzzle"`, `players: ["p1"]`, `outcome: "in_progress" | "solved"`), never the solution `digits`.
- **Snapshots:** `snapshot` emits JSON `{ "v": "KAKURO-1", "seed", "moves", "viewer", "steps", "last_msg" }`. `restore` validates version, seed (`1..1000000006`), viewer (`p1` or `spectator`), move cap, and full error-free replay, falling back to `init(0)` (seed `1`) on failure.

## Commands

| Command                       | Effect                                       |
| ----------------------------- | -------------------------------------------- |
| `as p1\|spectator`            | Choose the viewer                            |
| `set <row> <col> <digit>`     | Fill a white cell with 1 to 9                |
| `clear <row> <col>`           | Empty a white cell                           |
| `mark <row> <col> <digits>`   | Toggle pencil marks, such as `mark 1 2 357`  |
| `check`                       | Count right runs and name the broken ones    |
| `hint`                        | Fill the first empty or wrong cell           |
| `next`                        | Deal the next puzzle once this one is solved |
| `new <seed>`                  | Start a new match                            |
| `help`, `quit`                | Show the commands, or end the session        |

## Surfaces, build, and test

All rules, projections, and 19 inline `expect` tests live in `core/App.roc`. `app.toml` declares web adapter route `/kakuro` and `wasm_bundle = "web/kakuro-web.wasm"`.

- `program/build.sh` builds `program/kakuro.wasm` for `roc-world`.
- `web/build.sh` builds `web/kakuro-web.wasm` for `roc-web-wasm`.
- `stdio/build.sh` builds `stdio/kakuro-stdio` for line-oriented `roc-stdio`.

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/kakuro/program/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/kakuro/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kakuro/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kakuro/stdio/build.sh
```
