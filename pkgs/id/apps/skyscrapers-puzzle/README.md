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

- `b3 5` writes height 5 into row B, column 3. `b3 0` or `clear b3` empties the
  cell. Given cells, shown in parentheses, cannot change.
- `note b3 125` toggles pencil marks 1, 2 and 5 in an empty cell, which then
  shows `*`; the records list every cell's marks.
- `select b3` picks a cell; a bare height from 0 to 5 then fills it, and a click
  on the board selects the cell under the pointer.
- `undo` takes back the last change to a value or its pencil marks.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

The status line counts filled cells, cells that repeat a height in their row or
column, and clues whose line is full but shows a different number of towers.
Once the grid is solved, further moves, notes and undos are refused until a new
puzzle is dealt.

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

`records()` reports the puzzle number, the four lines of clues, the given cells,
the current values and pencil marks, the selected cell, the filled, conflict and
clue counts, the move count, whether it is won, the board and a hash. The
solution never appears in the records or the view.

A snapshot holds the seed, every accepted command and the hash. Restoring
replays the commands and refuses the snapshot when the replay hash does not
match.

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
