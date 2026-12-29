# Cage Sudoku: native tutorial

Play a complete 4×4 puzzle through the standalone Roc terminal host. Put the
digits 1–4 in each row, column and 2×2 box exactly once. A cage cannot repeat a
digit, and its cells must add to its target.

- `cages` lists every cage (`CAGE <i> target=<T> placed=<P> cells=<csv>`); `cage <number>` inspects a single cage by zero-based index (`0`–`7` on 4×4, `0`–`35` on 9×9).
- `set 2 3` enters `3` at cell `2`; `clear 2` removes it. Asterisks (`*`) mark fixed clues, and cell/digit/cage indices must be canonical 1–2 digit integers (`0`–`99`, no leading zeros).
- `check` prints `EMPTY <N>` or `SOLVED`, `undo` rewinds up to `64` accepted changes (`UNDONE` or `Nothing to undo.`), `restart` reopens the current size, `help` prints the command list, and `quit` emits `BYE cage-sudoku`. A conflicting move never changes the board.

Build and exercise the actual program through Fleet using the pinned Roc
environment in `pkgs/id-explorer/starter-tools.nix`. The focused command inside
that environment is `cd ../id/examples/cage-sudoku-stdio && bash build.sh &&
python3 -B smoke.py ./cage-sudoku` (prints `ID_CAGE_SUDOKU_NATIVE_OK`,
`ID_CAGE_SUDOKU_NINE_OK`, `ID_CAGE_SUDOKU_CHECKPOINT_OK`, and
`ID_CAGE_SUDOKU_CANDIDATES_OK`). This is not yet a hosted game.

`puzzle 9` opens a complete 9×9 practice grid with 3×3 boxes and 36 cages.
Use cell numbers 0–80 and digits 1–9. `puzzle 4` returns to the tutorial.
Changing puzzles starts a fresh board; `restart` keeps the selected size.

`save` prints `SAVE CS1:<side>:<digits>` (`side` is `4` with 16 digits or `9`
with 81 digits, using `0` for blanks). `load <token>` enforces an 87-byte
UTF-8 cap, switches to that size, and recomputes puzzle completion (`RESTORED`
or `ERROR invalid checkpoint`). It rejects altered clues, rule conflicts, bad
digits, and noncanonical sizes. Successful load clears undo history; a failed
load changes nothing. This is not a hosted save or proof of a ranked score.

Use `candidates <cell>` on a blank cell to list digits that would pass the
current row, column, box, and cage checks. It does not solve ahead, place
a digit, or add an undo step. This works for both tutorial sizes.

## Frame format and replies

Implemented in [`main.roc`](main.roc): each frame prints `CAGE SUDOKU playing`
(or `CAGE SUDOKU solved`), `<index>:<digit|.>[*]` rows, and a reply line.
Startup and `restart`/`puzzle 4|9` print `Fill the grid with 1–4. Use cages to
see the sums, or help.` (4×4) or `Fill the 9x9 grid with 1–9. Use cages to see
the sums, or help.` (9×9); a blank line is a no-op returning the current model.
Other replies are `PLACED`, `CLEARED`, `UNCHANGED`, `SOLVED`, `CANDIDATES
<index>: <digits|none>`, `Clear the cell before previewing candidates.`,
`Puzzle solved. Use undo or restart.`, `Unknown command. Type help.`, or
`ERROR ...` (`ERROR choose puzzle 4 or puzzle 9`, `ERROR unknown cage`, `ERROR
expected a cell index`, `ERROR cell out of range`, `ERROR cell or digit out of
range`, `ERROR fixed clue`, `ERROR repeated digit in row, column, or box`,
`ERROR cage <i> cannot reach its target`, `ERROR invalid puzzle`, `ERROR
expected cell and digit`, `ERROR invalid checkpoint`).

## Host ABI & Platform Contract

- Targets the native `x64musl` 3-callback stdio platform in
  [`../roc-stdio/platform.roc`](../roc-stdio/platform.roc) (`roc_init`,
  `roc_update`, `roc_view`), driven by
  [`../roc-stdio/host/src/stdio_host.zig`](../roc-stdio/host/src/stdio_host.zig)
  (see [`../roc-stdio/README.md`](../roc-stdio/README.md)). `init : U64 -> Model`
  ignores the host `U64` seed/mode code and always opens the 4×4 puzzle.
- Distinct from the Wasm host contracts in
  [`../roc-world/ABI.md`](../roc-world/ABI.md) (Plaza ABI v1) and
  [`../roc-web-wasm/ABI.md`](../roc-web-wasm/ABI.md) (Web Wasm ABI v1): the
  3-callback `roc-stdio` platform ships no `app.toml` manifest and omits
  `layout`, `records`, `wants` (see
  [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)
  and [`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)),
  `snapshot`, and `restore`.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` is tracked in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with `5`–`60` minute per-job timeouts).
