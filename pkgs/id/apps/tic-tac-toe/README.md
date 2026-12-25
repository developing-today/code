# Roc tic-tac-toe world

An arcade tic-tac-toe world program for `id`, sharing the platform in
`../../examples/roc-world`: a first-to-3 match of rounds, for two players
(`duo`) or solo against a deterministic CPU (`cpu`). `update` is a pure
function of the event, so the journal replays it exactly.

## Gameplay

- **Match**: the first side to win 3 rounds is champion. Drawn rounds
  score for neither side. `reset`/`restart` (any capitalisation) starts
  a fresh match keeping the cpu/duo setup, and `next` after a champion
  is crowned starts the next match the same way. Points run alongside
  the round score: 100 per round win and 25 per draw, per side.
- **Rounds**: ordinary tic-tac-toe on cells `0`-`8`. X starts round 1 and
  the starter alternates every round (O starts round 2, X round 3, ...).
  When a round ends — a winning line, or a full board for a draw — the
  score updates once and `n`/`next`/`enter`/`space` (an empty line in
  the terminal) starts the next round.
- **Moves**: send a cell digit (`0`-`8`) or click a cell: a
  click-classified primary pointer `release` on column `x` of the board's
  row (row 0 of the view) plays cell `x`, and a tap on a rendered grid
  cell (rows 1-3, columns 0/4/8) plays that cell too, so an Android tap
  on the board is a move (#18751). Occupied cells, moves after a round
  ends, and unknown text commands answer with a feedback note instead
  of silence; pointer presses/drags/off-board clicks stay silent.
- **Hint/Auto**: `hint`/`h`/`help` names the best cell for the side to
  move (win, block, center, corners, edges) without playing it; `auto`
  plays it. During a round the view shows that hint, a `WINNING MOVE`
  line when the side to move can win, or `DANGER: <side> can win at
  <cell> - block there` when the opponent threatens to.
- **CPU mode**: send `c` before the match starts (round 1, no plays,
  no scores) to toggle between `duo` and `cpu`, or the words `cpu`/`duo`
  to set the mode outright. The human is X and the
  CPU is O. The CPU replies inside the same update as the human move —
  and opens the round itself when O is the starter — choosing
  deterministically: (1) a winning move for O, (2) a block of X's winning
  move, (3) the center, (4) corners `0, 2, 6, 8`, (5) edges `1, 3, 5, 7`,
  first empty cell in that priority. Its one weakness is the **blunder
  window**: when `(round + plays) % 4 == 0` at its decision time it plays
  the first empty cell (`0`-`8`) instead. Difficulty escalates with the
  series — LEVEL 1 in rounds 1-2 (blunder window `% 4`), LEVEL 2 from
  round 3 (`% 6`), LEVEL 3 at match point (either side on 2 round wins:
  no blunder at all, and the view flags `MATCH POINT`). The view shows
  `CPU: wobbly` when the next CPU move would blunder, otherwise
  `CPU: sharp`. A restored snapshot with the CPU to move is not a dead
  end: `next`/`cpu`/`auto` let the CPU move.
- **View**: line 1 keeps the legacy board format (so click row 0 still
  maps column `x` to cell `x`), followed by the rendered grid — winning
  line cells lowercased — the match score, and a status/controls line:

  ```text
  XXXOO----  plays=5 winner=X
  x | x | x
  O | O | -
  - | - | -
  MATCH X 1 - 0 O  draws 0  round 1  first to 3  mode duo
  GOAL first to 3  POINTS X 100 - 0 O  LEVEL 1
  Round to X — N for next round
  [0] [1] [2] [3] [4] [5] [6] [7] [8] [Hint] [Auto] [Next] [Cpu] [Reset]
  ```

  The last line is the declared button row for the default-controls
  deck; the buttons send the same words the text box and terminal
  accept (`Hint`, `Auto`, `Next`, `Cpu`, `Reset`, cell digits), in any
  capitalisation.

  A champion instead shows `Champion X! reset for a new match (Next also works)`; during a
  round the last line shows the controls (plus the CPU sharp/wobbly
  indicator in CPU mode).

Records are published as JSON with the full match state — `board`,
`plays`, `winner`, `x_wins`, `o_wins`, `draws`, `round`, `mode`,
`champion`, `points_x`, `points_o`, `level`, `hint_cell` (9 = none),
`danger` (1 when the opponent can win next move) — plus an `app_result` whose `outcome` is the champion if one
is crowned, else the round winner / `draw` / `in_progress`, whose
`score` is `x_wins`, and whose `summary` describes the match. So
`id world records` and `id world mirror` show the match and can
replicate it peer-to-peer.

Snapshots are `T2` + the 9-character board + `x_wins`, `o_wins`,
`draws`, and `round` as single digits + the starter (`X`/`O`) + the mode
(`D` duo / `C` cpu), e.g. `T2----O----1002OD` (round 2, O started and
took the center, X leads 1-0). Restore validates the whole match state —
board shape and mark counts for the starter, at most one side holding a
line, scores within the first-to-3 cap and never both 3, round 1-9, and
scores plus draws accounting for every finished round — and requires the
restored model to snapshot back to the exact input; the champion is
derived from a score of 3. A bare legacy 9-character board still
restores as round 1 of a duo match, scoring its winner or draw.
Malformed or impossible snapshots restore to a fresh match. (A match
that runs past round 9 or 9 draws outgrows the single-digit fields; its
snapshot then restores to a fresh match rather than a corrupt one.)

## Build and test

```sh
# Run the 39 inline `expect` tests in game/Game.roc
roc test game/main.roc

cd program
ROC=/path/to/roc ZIG=zig ./build.sh
```

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/tic-tac-toe.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 34  (plays cell 4)
```

## Manifest & Platforms (`app.toml`)

- **App ID / Version**: `tic-tac-toe` (`0.1.0`)
- **Web Interface**: `mode = "adapter"`, `route = "/tic-tac-toe"`, `wasm_bundle = "web/tic-tac-toe-web.wasm"`
- **Supported Platforms**: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input**: `default_surface = "text"`, `line_mode = true`
- **Purity & Permissions**: `purity = "pure"`, `permissions = []` (`wants` returns `"{}"`)

## Adapters (`roc-web-wasm` and `roc-stdio`)

All game logic lives in the platform-agnostic Roc package `game/` (`game/Game.roc`),
shared between `program/main.roc` (`roc-world` for `id` CLI/server),
`web/main.roc` (`../../examples/roc-web-wasm/` for direct browser execution, producing `web/tic-tac-toe-web.wasm`),
and `stdio/main.roc` (`../../examples/roc-stdio/` for line-oriented native stdio with zero ANSI ESC bytes; accepts the same game commands as the text surface — `0`-`8`, `hint`, `auto`, `next`/`enter`/`space`/empty line, `cpu`/`duo`/`c`, `reset`/`restart` — plus `state`/`board`, `records`, and `quit`/`exit`):

```sh
cd web
ROC=/path/to/roc ZIG=zig ./build.sh
# Or build and stage tic-tac-toe via the multi-app browser builder (omit `tic-tac-toe` to build all apps):
bash ../../examples/roc-web-wasm/build-apps.sh tic-tac-toe

# Native line-oriented stdio binary:
cd ../stdio
ROC=/path/to/roc bash ./build.sh
```
