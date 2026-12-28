# Nonogram Picross

A deterministic single-player picture-logic puzzle for `roc-world`,
`roc-web-wasm` and line-oriented `roc-stdio` (#26126).

Each row and column has a clue: the lengths of its runs of filled cells, in
order. Fill the grid so every line matches its clue; the filled cells draw
a hidden picture. The game is won when the filled cells equal the picture,
and lost at the strike limit (three strikes, or two at tier 3+): a strike
is a move that adds a wrong fill (clearing it afterwards does not refund
the strike), and the view warns `DANGER: one strike left` at one strike
from the limit. Marking a cell empty is optional and only helps you keep
track. The view always shows `GOAL:` (with the target filled-cell count),
`SCORE:` and `GRADE:` (S–F; a clean solve is S, a loss is F, a win never
grades below D, and in progress the grade is provisional) lines.

## Deals

The seed picks a picture from the bank (5×5, 10×10 and 15×15) and one of
its eight rotations and reflections. At deal time a line solver must settle
every cell from the clues alone, which proves the clues have exactly one
solution; a picture that fails the check is skipped. `init(seed)` deals
from every size at attempt 0 (the legacy deal). Every re-deal — `reset`,
`next`, `new` — advances an `attempt` salt that shifts both the picture
and the transform, so a revealed, lost or memorised board is never
replayed for free, and choosing a seed cannot dodge the lineage: `tier`
(rises on a win, eases on a loss) and `debt` carry across all of them.

## Controls

Rows and columns are numbered from 1 in text commands.

| Surface     | Action                                                                                                                                                                                                                           |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `fill <row> <col>` (`f`), `mark <row> <col>` (`m`/`x`), `clear <row> <col>` (`c`/`erase`)                                                                                                                                        |
| stdio, text | `row <row> <pattern>` (`setrow`): set a whole row, `#` filled, `x` marked, `.` unknown                                                                                                                                           |
| stdio, text | `reset`/`restart`/`retry` re-deals a salted attempt (always live, charges debt); `new`/`deal <seed> [5\|10\|15]` deals a chosen seed at the next attempt                                                                         |
| stdio, text | `undo` (`u`/`back`) takes back a move, even the fatal strike — capped at 6 per puzzle, escalating debt fee; `hint` (`h`) fills one picture cell — capped (2/3/4 by size, one fewer at tier 2+), escalating debt fee              |
| stdio, text | `next` (`n`/`skip`) is always live: a win escalates size 5→10→15 and tier and halves debt; a loss eases size and tier (+10 debt); a mid-game skip is a forfeit charged by strikes                                                |
| stdio, text | `help` (`?`/`commands`) toggles the how-to-play block under the grid                                                                                                                                                             |
| web, world  | Verbatim state-aware `Buttons:` row under the grid (e.g. `Buttons: hint \| next \| reset \| help \| new 2 5 \| new 2 10 \| new 2 15`); every label is an exact accepted command in that state, and a tap runs the label under it |
| web, world  | Tap a cell (primary) to fill or clear it; secondary click marks or clears it. Pointer `x` is the column and `y` the row, from 0.                                                                                                 |

The view prints the column clues above the grid and the row clues to its
left, with `ok` beside every line whose filled cells already match its clue.
Live arcade score: +10 per correct fill, +25 per finished line, −15 per
wrong fill, −25 per strike, minus the lineage `debt`, plus a size bonus
on the win. Debt charges hints (30, 60, 90, …), undos (15, 30, 45, …,
+35 when one removes a strike) and forfeits (skip/new/reset); it
survives reset, skip, new, undo and restore, and a win-`next` halves it.
The hint and undo counters also survive undo, so an assist cannot be
laundered by taking it back, and probing by fill-then-undo costs debt
and grade. Filled/target, mistakes, strikes and finished lines are shown
in the status line, and every move reports what it did (including strike
and DANGER warnings) in a message line.
Junk or illegal input (out of range, malformed, wrong arity, a cell
already in that state, an exhausted hint/undo, or any move after the win
or loss) is a loud `ERROR:` message with zero game-state change — grid,
history, strikes, debt and attempt all stay put.
After a loss, `next` deals an easier puzzle, `reset` re-deals the seed
at a new attempt, and `undo` takes back the fatal move for a fee.

## State

`snapshot` encodes a JSON `version: 1` object with `version`, `seed`,
`size_pref` (`0`, `5`, `10`, or `15`), `history`, `cells`, `won`, and the
optional `strikes`, `lost`, `message`, and `show_help` fields. The
lineage fields `attempt`, `tier`, `debt`, `hints_used`, and `undos_used`
are additive and encoded only when nonzero, so a fresh legacy-shaped
game encodes byte-identically to the old format.
`restore` validates `version == 1`, numeric `seed`, and a valid `size_pref`,
re-deals (at the stored attempt) and replays `history`, and checks that
`cells`, `won`, and (when present) `strikes`/`lost` match the replayed
state; otherwise it restores `init(0)`. Forged lineage is tightened to
reachable states: tier ≤ 4, undos ≤ cap, an explicit `hints_used` within
the cap and at least the hints in history, and `debt` at least the assist
fees those counters imply. Legacy version-1 snapshots without the
optional fields still restore — attempt/tier/undos default to 0,
`hints_used` is derived from the history, debt from the escalating hint
fees, strikes are recomputed by the replay (which is permissive about
moves after the strike limit and hints past the cap, so legacy histories
reproduce exactly), and the message defaults to blank.

`records` emits JSON containing `app_id` (`"nonogram-picross"`), `seed`,
`size`, `row_clues`, `col_clues`, `cells`, `moves`, `won`, `lost`,
`strikes`, `strikes_left`, `score`, `grade`, `mistakes`, `attempt`,
`tier`, `debt`, `hints_used`, `undos_used`, `picture` (empty
string `""` until won, then the picture's name), and `app_result` (`app_id`,
`result_kind: "completion"`, `players: ["player"]`, `outcome: "won" |
"lost" | "in_progress"`, `summary: "<size>x<size> in <moves> moves"`).

## Manifest and capabilities

In `app.toml`, `id = "nonogram-picross"` (`name = "Nonogram Picross"`,
`version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle",
"logic"]`, `[program] kind = "roc-world"`, `source = "program/"`) declares
`[interfaces.web]` `mode = "adapter"`, `route = "/nonogram-picross"`,
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html",
"roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface =
"text"`, `line_mode = true`, `wasm_bundle = "web/nonogram-picross-web.wasm"`,
`purity = "pure"`, and `permissions = []`. `game/Game.roc` defines
`wants = |_model| "{}"` (line 924).

## Build and test

From the repository root (remote CI is the supported verification path;
`game/Game.roc` contains 56 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/nonogram-picross/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nonogram-picross/stdio/build.sh
node pkgs/id/apps/nonogram-picross/test-web.mjs
```

Build outputs, verification, and adapter entrypoints:

- `program/build.sh` builds `program/nonogram-picross.wasm` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `web/build.sh` builds `web/nonogram-picross-web.wasm` with the same WASM pipeline and checks `wasm_size_budget nonogram-picross nonogram-picross-web.wasm`.
- `stdio/build.sh` builds `stdio/nonogram-picross-stdio` (`--target=x64musl`).
- `test-web.mjs` instantiates `web/nonogram-picross-web.wasm` via `../../examples/roc-web-wasm/web/runtime.mjs`, solves deals from clues with an independent line solver via pointer clicks, and verifies snapshot round-trips, illegal-move rejection, and hidden-picture secrecy until won.
- All three build scripts reject extra arguments (`exit 2`), and `test-web.mjs` throws on unexpected CLI arguments.
- All game rules live in `game/Game.roc`; `program/main.roc` and `web/main.roc` export `Game.program`, while `stdio/main.roc` exports `Game.stdio_program`.

## Host ABI & Platform Contract

This app binds to the three canonical Roc host platforms via thin entrypoints:

- **Native world host (`program/main.roc` -> `Game.program`):** targets [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and conforms to [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`roc-world`, plus adapter-backed `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`).
- **Browser WASM host (`web/main.roc` -> `Game.program`):** targets [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and conforms to [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), emitting `web/nonogram-picross-web.wasm` for route `/nonogram-picross` (`[interfaces.web] mode = "adapter"`).
- **Stdio host (`stdio/main.roc` -> `Game.stdio_program`):** targets [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and the line-oriented Zig host protocol in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (documented in [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants`:** `game/Game.roc` (line 924) returns `wants = |_model| "{}"`, matching `app.toml` (`purity = "pure"`, `permissions = []`, `default_surface = "text"`, `line_mode = true`).
