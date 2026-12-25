# Futoshiki (futoshiki)

Futoshiki, the inequality number puzzle, for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26182).

The app is pure: it reads no clock and no random source. A seed from 1 to 1000000 picks one of the ten puzzles in the bank and one of sixteen ways to show it: the eight rotations and reflections of the grid, each with the digits as they are or turned around (1 for 5, 2 for 4), which turns every sign around too. Every view of every puzzle has exactly one solution. The bank was checked with an exhaustive search when it was built, and the tests check it again.

## Rules

1. Fill the 5×5 grid with the digits 1 to 5 so that each row and each column holds each digit once.
2. A sign between two cells says which one holds the larger digit. Across a row, `>` means the left cell is larger and `<` means the right one is. Between rows, `v` means the upper cell is larger and `^` means the lower one is.
3. Given digits stay fixed.
4. A placement that breaks a rule is allowed and shown as a conflict. The puzzle is solved when every cell is filled and nothing conflicts.

A refused command changes nothing and says why, for example `ERROR: given_cell r1c1`, `ERROR: invalid_digit 1 to 5` or `ERROR: solved`.

## Commands

| Command                      | Effect                                                  |
| ---------------------------- | ------------------------------------------------------- |
| `set <row> <col> <digit>`    | Put a digit in a cell; `s` is short for `set`           |
| `clear <row> <col>`          | Empty a cell                                            |
| `pencil <row> <col> <digit>` | Turn a pencil mark on or off; `p` is short for it       |
| `hint`                       | Fill the first cell, row by row, that is empty or wrong |
| `undo`                       | Take back the last set, clear or hint        |
| `next`                       | Deal the next puzzle once this one is solved |
| `check`                      | List the cells in conflict, or count the empty ones     |
| `new [seed]`                 | Start puzzle seed 1 to 1000000, or the next seed        |
| `restart`                    | Start the same seed again                               |
| `help`, `quit`               | Show the commands, or end the session                   |

Rows and columns are numbered 1 to 5 from the top left.

## Records and saves

A live arcade score (100 a filled cell, 50 off a conflict cell, 150 off a hint, 500 for the solve) and a button row show in the view; solving reports the score and a grade by hints taken (S/A/B/C). Records carry the puzzle and view numbers, the grid in the notation above, the cells, the givens, the pencil marks, the conflicts, the move and hint counts, the journal and an `app_result` whose outcome is `solved` or `in_progress`. Records never carry the solution.

A snapshot holds the seed, the puzzle and view, the cells, the pencil marks, the counts and the journal. A restore rebuilds the puzzle from the bank. It refuses a snapshot with a cell that is not a digit or `.`, a change to a given or a pencil mark outside 1 to 5, and starts seed 1 instead.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/futoshiki/core/main.roc
bash apps/futoshiki/program/build.sh
bash apps/futoshiki/web/build.sh
bash apps/futoshiki/stdio/build.sh
```

The layout follows the other games here: the game lives in `core/App.roc`, and the `program/`, `web/` and `stdio/` adapters each wrap it.

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/futoshiki/app.toml` (`id = "futoshiki"`, `version = "0.1.0"`, `route = "/futoshiki"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/futoshiki-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (11 `expect` checks via `roc test pkgs/id/apps/futoshiki/core/main.roc`)
