# Signal Loom

Light every relay by tapping tiles to turn the wires clockwise. The gold star supplies power and can also rotate. A solid line carries power from the star. Dashed lines have no power. There is no time or turn limit. Use the arrow keys to move, Enter or Space to turn, H to show a suggested repair, and U to undo.

The default board is a three-turn introduction. Boards 4, 11 and 22 introduce larger fields up to 6 × 6. Send a starting board to another player with **Copy challenge link**. **Play today’s relay** selects the same board worldwide from the current UTC day. The last 96 solved boards keep their personal best turn counts in this browser when storage works. Undo retains up to 1,024 actions. Restart discards the current run.

A link such as `/try/signal/?dock=3&board=314` identifies the dock (1–64) and starting puzzle (1–999999). Invalid values revert independently to 1. No player name, score or current progress travels in the link. Players solve the same challenge independently. Normal challenges keep scores local.

For a crew competition, open **Play Signal Loom** inside a shared Drift Haven dock. Residents can explicitly post a completed solution up to 150 turns long. The Worker replays it, records the best valid turn count for that resident and awards a star once per beacon. The dock shows the top five. Lighting the beacon changes the board. Posting is optional and ordinary challenge links omit the competition flag.

## Generation

Each seed builds a deterministic spanning tree, avoiding four-way hubs that cannot rotate. The bounded fallback attaches each new cell to an earlier neighbor. The scramble only rotates tiles, preserving a path to a solution. Power follows reciprocal edges from the star. A full field is accepted even if its solution differs from the initial tree. A hint suggests a clockwise turn toward that tree and never spends a move.

## Verification

From `pkgs/id-explorer` on a Fleet runner with Chromium and the existing browser dependencies, run the following commands.

```sh
node --test test/signal.test.mjs
CHROME_BIN=$(command -v chromium) node --experimental-transform-types signal/browser.mjs
```

The model checks use a separate connected-components oracle. Browser checks cover the tutorial, controls, undo, restart, shared links, saved bests, layout, network isolation and all three canvas previews. Ship only `index.html`, `style.css`, `app.mjs`, `model.mjs` and `preview.mjs`.
