# Skyscrapers

A deterministic 5 by 5 Skyscrapers puzzle for Plaza across `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`. Place a tower of height 1 to 5 in
every cell so that no height repeats in a row or a column. Each clue around the
edge counts the towers seen from that side, where a tower hides every shorter
tower behind it.

```
       1  2  3  4  5
       1  2  5  4  3
     +---------------+
A  1 | .  .  .  .  . | 3
B  2 | . [.] .  .  . | 2
```

## Controls

Every command below is typed exactly as shown, in the text box or the
terminal, and the view's `Buttons:` row offers the live ones verbatim for
the default-controls deck: heights for the selected cell, `select …` for
the next cell to work on, `hint` while hints remain, `undo` with something
to undo, `reset` once something is spent, and `next` / `retry` once the
puzzle is over. A whole game can be played from the Buttons row alone.

- `b3 5` writes height 5 into row B, column 3. `b3 0` or `clear b3` empties the
  cell. Given cells, shown in parentheses, cannot change.
- `note b3 125` toggles pencil marks 1, 2 and 5 in an empty cell, which then
  shows `*`; the records list every cell's marks.
- `select b3` picks a cell; a bare height from 0 to 5 then fills it, and a click
  on the board selects the cell under the pointer.
- `undo` takes back the last change to a value or its pencil marks. It refunds
  neither the move nor a hint, so undo/redo cycles burn the move budget.
- `hint` fills the first empty or wrong non-given cell with its correct
  height, for 150 score and one of the level's limited hints; undoing or
  resetting does not refund it, and the cap means hints alone can never
  solve a puzzle.
- `next` after solving deals the next puzzle one level up: fewer moves and
  hints, a bigger win bonus. `retry` after losing replays the same puzzle
  one level down; `reset` restarts the same puzzle at the same level with
  hints already spent still spent (replaying a won puzzle earns nothing
  twice). `new` deals a fresh puzzle: free after a win, eased after a loss,
  and a forfeit while playing (-100, a loss, the streak gone). `help`
  reprints the command list.

Unknown commands answer `ERROR: …` and understood-but-refused commands
(given cell, same height, `next` before solving, no hints left, moves after
the puzzle is over, …) answer `NOTICE: …`; either way nothing but the
message changes — grid, score, history and snapshot are exactly as before.
Non-click pointer traffic is ignored silently.

## Campaign, score and grade

Level 1 allows 60 moves and 10 hints; each level up allows 5 fewer moves
(floor 30 at level 7) and one fewer hint (floor 3 at level 8), and pays 100
more win bonus over the base 500. Spending the last move without solving
loses the puzzle at grade F. The view shows `GOAL:` and `DANGER:` lines
(moves and hints left, conflicts, clues off) above a score line with the
puzzle score, campaign total, grade, filled count, moves, hints, streak and
wins/losses. The puzzle score is 25 per filled non-given cell, minus 50 per
conflict cell, 25 per full clue line that counts wrong and 150 per hint,
plus the win bonus; it can go negative. The total only moves once per
attempt — the puzzle score on a win, a flat -200 on a loss, -100 on a
forfeit — so filling cells and then losing cannot farm it. Solving earns a
grade by hints spent: S for none, A for 1-2, B for 3-5, C beyond that; a
loss is F. The score line shows the projected grade while playing. Once the
grid is solved or lost, moves, notes, hints, selection and undo are refused
until `next`, `retry`, `reset` or `new` deals again. Neither the seed nor
the puzzle number is shown in the view or records, so the deal cannot be
regenerated from them.

## Generation

Each puzzle number seeds a xorshift generator. The solution is a Latin square
built from a cyclic pattern with shuffled rows, columns and heights, and the 20
clues are counted from it. A solver then counts the answers the clues allow,
filling cells in reading order and pruning heights that a clue rules out. While
it finds a second answer, the first cell where that answer differs from the
solution becomes a given, so every deal has exactly one answer. Most deals need
no givens at all. Every host computes the same clues and givens from the same
number.

## State and records

`records()` reports the level, campaign total, streak and wins/losses, the four
lines of clues, the given cells, the current values and pencil marks, the
selected cell, the filled, conflict and clue counts, moves and hints used and
left, the score, the grade once won or lost (null before that) and the projected
grade, whether it is won or lost, the board and a hash. The solution, the seed
and the puzzle number never appear in the records or the view; the score is
derived from the public grid, the clues and the hint count.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands (rebuilding the campaign additively) and refuses the
snapshot when the replay hash does not match. The hash covers hints, moves,
level, streak, wins, losses and total as well as the grid, so editing the
history to refund a hint or a loss is refused; legacy snapshots taken before
the campaign fields existed still restore through the old grid-only digest.

## Platforms and build

`app.toml` declares `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`,
`roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` with
`default_surface = "text"`, `line_mode = true`, web route `/skyscrapers-puzzle`,
`wasm_bundle = "web/skyscrapers-puzzle-web.wasm"`, `purity = "pure"`, and
`permissions = []` (empty `wants` envelope).

Run these commands in the pinned ID build environment, starting in this app's
directory:

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
bash stdio/build.sh
node test-web.mjs
```
