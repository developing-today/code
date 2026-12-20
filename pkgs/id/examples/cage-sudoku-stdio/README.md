# Cage Sudoku: native tutorial

Play a complete 4×4 puzzle through the standalone Roc terminal host. Put the
digits 1–4 in each row, column and 2×2 box exactly once. A cage cannot repeat a
digit, and its cells must add to its target.

- `cages` lists every cage with numbered cells, target, and current subtotal.
- `set 2 3` enters 3 at cell 2; `clear 2` removes it. Asterisks mark fixed clues.
- `check` shows remaining cells, `undo` rewinds accepted changes, and
  `restart` reopens the puzzle. A conflicting move never changes the board.

Build and exercise the actual program through Fleet using the pinned Roc
environment in `pkgs/id-explorer/starter-tools.nix`. The focused command inside
that environment is `cd ../id/examples/cage-sudoku-stdio && bash build.sh &&
python3 -B smoke.py ./cage-sudoku`. This is not yet a hosted game.

`puzzle 9` opens a complete 9×9 practice grid with 3×3 boxes and 36 cages.
Use cell numbers 0–80 and digits 1–9. `puzzle 4` returns to the tutorial.
Changing puzzles starts a fresh board; `restart` keeps the selected size.

`save` prints a portable local `CS1` token with the selected board size and
digits. `load <token>` switches to that size and recomputes puzzle completion.
It rejects altered clues, rule conflicts, bad digits, and noncanonical sizes.
Successful load clears undo history; a failed load changes nothing. This is
not a hosted save or proof of a ranked score.

Use `candidates <cell>` on a blank cell to list digits that would pass the
current row, column, box, and cage checks. It does not solve ahead, place
a digit, or add an undo step. This works for both tutorial sizes.
