# Roc tic-tac-toe world

An arcade tic-tac-toe world program for `id`, sharing the platform in
`../../examples/roc-world`: a first-to-3 match of rounds, for two players
(`duo`) or solo against a deterministic CPU (`cpu`). `update` is a pure
function of the event, so the journal replays it exactly.

## Gameplay

Commands are case-insensitive (`Hint`, `HINT`, and `hInT` are the same),
with whole-word aliases; every refused or unknown text command answers
with a `NOTICE` explaining why and never consumes a turn. The view's
last line is a state-aware declared button row —
`Buttons: [0] [1] ... [Hint] [Auto] [Cpu] [Reset]` — listing exactly
the commands valid right now (empty cells only while a move is wanted,
`Hint`/`Auto` only while that side can still afford them, `Next` only
when it advances something, `Cpu`/`Duo` only when the mode may change),
each of which works verbatim when typed.

- **Match and series**: the first side to win 3 rounds is champion.
  Drawn rounds score for neither side. Matches form a series: the
  series record (`series X a - b O`) survives `next`/`reset` rematches,
  and resetting an unfinished match while trailing concedes a series
  point to the leader, so reset cannot wipe the record or dodge a loss
  (a tied reset is free). Points run alongside the round score: 100 per
  round win and 25 per draw, per side, minus assist penalties (below),
  and can go negative. When a champion is crowned each side gets a
  grade: `S` for a clean sweep with no assists, `A`/`B`/`C` for
  assisted or closer wins, `C`/`D`/`F` for losing narrowly, clearly, or
  without a round.
- **Rounds**: ordinary tic-tac-toe on cells `0`-`8`. X starts round 1 and
  the starter alternates every round (O starts round 2, X round 3, ...).
  When a round ends — a winning line, or a full board for a draw — the
  score updates once and `n`/`next`/`enter`/`space` (an empty line in
  the terminal) starts the next round; `next` after a champion starts
  the next match in the same setup.
- **Moves**: send a cell digit (`0`-`8`) or click a cell: a
  click-classified primary pointer `release` on column `x` of the board's
  row (row 0 of the view) plays cell `x`, and a tap on a rendered grid
  cell (rows 1-3, columns 0/4/8) plays that cell too, so an Android tap
  on the board is a move (#18751). Occupied cells, moves after a round
  ends, `9`, `undo` (there is no undo — moves stand), and unknown text
  commands answer with a `NOTICE` instead of silence; pointer
  presses/drags/off-board clicks and the empty host tick stay silent.
- **Hint/Auto (paid assists)**: `hint`/`h`/`help` names a strong cell
  for the side to move without playing it; `auto` plays it. Both are
  charged to that side's points — hint 25, auto 50, at most 100 points
  of assists per side per match, going into debt below zero — so
  neither can be farmed for free, and using them lowers the match
  grade. There is no free always-on hint line and records do not
  publish the hint cell. During a round the view warns instead:
  `WINNING MOVE` when the side to move can win, or `DANGER` when the
  opponent can win next move (including a two-threat fork) or is at
  match point.
- **CPU mode**: send `c` before the match starts or between matches to
  toggle between `duo` and `cpu`, or the words `cpu`/`solo` and
  `duo`/`versus` to set the mode outright; mid-game relabelling is
  refused with a `NOTICE`. The human is X and the CPU is O. The CPU
  replies inside the same update as the human move — and opens the
  round itself when O is the starter — playing deterministically and
  usually sharply, with occasional blunders the view telegraphs as
  `CPU: wobbly` (otherwise `CPU: sharp`). Difficulty escalates within a
  match (LEVEL 1 early, LEVEL 2 from round 3, LEVEL 3 at match point,
  flagged `MATCH POINT`) and across the series: winning a match makes
  the rematch CPU sharper, losing one makes it ease off so the retry is
  winnable. A restored snapshot with the CPU to move is not a dead end:
  `next`/`cpu`/`auto` let the CPU move (uncharged).
- **View**: line 1 keeps the legacy board format (so click row 0 still
  maps column `x` to cell `x`), followed by the rendered grid — winning
  line cells lowercased — the match/series score, goal/points/grade,
  any warning or notice, and the button row:

  ```text
  XXXOO----  plays=5 winner=X
  x | x | x
  O | O | -
  - | - | -
  MATCH X 1 - 0 O  draws 0  round 1  first to 3  mode duo  series X 0 - 0 O
  GOAL first to 3  POINTS X 100 - 0 O  GRADE X - O -  LEVEL 1
  Round to X — N for next round
  Buttons: [Next] [Reset]
  ```

Records are published as JSON with the full match state — `board`,
`plays`, `winner`, `x_wins`, `o_wins`, `draws`, `round`, `mode`,
`champion`, `points_x`, `points_o` (net of penalties, possibly
negative), `penalty_x`, `penalty_o`, `series_x`, `series_o`, `grade_x`,
`grade_o`, `level`, `hint_cell` (always 9 = none; the best cell is a
paid assist and is not published), `danger` (1 when the opponent can
win next move) — plus an `app_result` whose `outcome` is the champion
if one is crowned, else the round winner / `draw` / `in_progress`,
whose `score` is `x_wins`, and whose `summary` describes the match. So
`id world records` and `id world mirror` show the match and can
replicate it peer-to-peer.

Snapshots with no assist penalties, no series record, and single-digit
draws/round keep the legacy `T2` form — `T2` + the 9-character board +
`x_wins`, `o_wins`, `draws`, and `round` as single digits + the starter
(`X`/`O`) + the mode (`D` duo / `C` cpu), e.g. `T2----O----1002OD` —
and round-trip byte-identically. Anything else uses the additive `T3`
form (two-digit draws/round, so long draw-heavy matches survive, plus
assist-penalty units and the series record), so penalties and the
series cannot be refunded by snapshot/restore. Restore validates the
whole state — board shape and mark counts for the starter, at most one
side holding a line, the winner having made the last move, starter
parity matching the round, scores within the first-to-3 cap and never
both 3, no champion with a round still in progress, scores plus draws
accounting for every finished round, penalties within the assist cap —
and requires the restored model to snapshot back to the exact input; the
champion is derived from a score of 3. A bare legacy 9-character board
still restores as round 1 of a duo match, scoring its winner or draw.
Malformed, impossible, or forged snapshots restore to a fresh match.

## Build and test

Run from the repository root inside the pinned `pkgs/id` Nix shell:

```sh
# Run the 49 inline `expect` tests in game/Game.roc
nix develop ./pkgs/id --command roc test pkgs/id/apps/tic-tac-toe/game/main.roc

# Build roc-world, roc-web-wasm, and roc-stdio artifacts
nix develop ./pkgs/id --command bash pkgs/id/apps/tic-tac-toe/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tic-tac-toe/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tic-tac-toe/stdio/build.sh
```

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/tic-tac-toe.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 34  (plays cell 4)
```

## Host ABI & Platform Contracts

`app.toml` declares `id = "tic-tac-toe"`, `name = "Tic Tac Toe"`, `version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, `[interfaces.web]` `mode = "adapter"` / `route = "/tic-tac-toe"`, and `[platforms]` supporting `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/tic-tac-toe-web.wasm"`, `purity = "pure"`, `permissions = []`).

- **Host ABI & WANTS Protocol**: `game/Game.roc` exports `program` conforming to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md), with `game/Game.roc:601` declaring `wants = |_model| "{}"` (matching `purity = "pure"`, `permissions = []`) and 49 inline `expect` checks.
- **Adapter Bindings**: `program/main.roc` and `web/main.roc` both export `program = Game.program` (building `program/tic-tac-toe.wasm` and `web/tic-tac-toe-web.wasm`), while `stdio/main.roc` wraps `Game.program` in a line-oriented `program = { init, update, view }` adapter (building `stdio/tic-tac-toe-stdio`).

## Adapters (`roc-web-wasm` and `roc-stdio`)

All game logic lives in the platform-agnostic Roc package `game/` (`game/Game.roc`),
shared between `program/main.roc` (`roc-world` for `id` CLI/server),
`web/main.roc` (`../../examples/roc-web-wasm/` for direct browser execution, producing `web/tic-tac-toe-web.wasm`),
and `stdio/main.roc` (`../../examples/roc-stdio/` for line-oriented native stdio with zero ANSI ESC bytes; accepts the same game commands as the text surface — `0`-`8`, `hint`, `auto`, `next`/`enter`/`space`/empty line, `cpu`/`duo`/`c`, `reset`/`restart`, all case-insensitive — plus `state`/`board`, `records`, and `quit`/`exit`):

```sh
# Build and stage tic-tac-toe via the multi-app browser builder (omit `tic-tac-toe` to build all apps):
nix develop ./pkgs/id --command bash pkgs/id/examples/roc-web-wasm/build-apps.sh tic-tac-toe

# Or build the web and native stdio adapters individually:
nix develop ./pkgs/id --command bash pkgs/id/apps/tic-tac-toe/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/tic-tac-toe/stdio/build.sh
```
