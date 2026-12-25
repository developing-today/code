# Roc tic-tac-toe world

An arcade tic-tac-toe world program for `id`, sharing the platform in
`../../examples/roc-world`: a first-to-3 match of rounds, for two players
(`duo`) or solo against a deterministic CPU (`cpu`). `update` is a pure
function of the event, so the journal replays it exactly.

## Gameplay

- **Match**: the first side to win 3 rounds is champion. Drawn rounds
  score for neither side. `reset` (or `RESET`) starts a fresh match.
- **Rounds**: ordinary tic-tac-toe on cells `0`-`8`. X starts round 1 and
  the starter alternates every round (O starts round 2, X round 3, ...).
  When a round ends — a winning line, or a full board for a draw — the
  score updates once and `n`/`N`/`enter`/`space` starts the next round
  (unless a champion has been crowned; then only `reset` continues).
- **Moves**: send a cell digit (`0`-`8`) or click a cell: a
  click-classified primary pointer `release` on column `x` of the board's
  row (row 0 of the view) plays cell `x`, so an Android tap on the board
  is a move (#18751). Occupied cells, off-board cells, non-digits, and
  moves after a round ends are ignored.
- **CPU mode**: send `c`/`C` before the match starts (round 1, no plays,
  no scores) to toggle between `duo` and `cpu`. The human is X and the
  CPU is O. The CPU replies inside the same update as the human move —
  and opens the round itself when O is the starter — choosing
  deterministically: (1) a winning move for O, (2) a block of X's winning
  move, (3) the center, (4) corners `0, 2, 6, 8`, (5) edges `1, 3, 5, 7`,
  first empty cell in that priority. Its one weakness is the **blunder
  window**: when `(round + plays) % 4 == 0` at its decision time it plays
  the first empty cell (`0`-`8`) instead. The view shows `CPU: wobbly`
  when the next CPU move would blunder, otherwise `CPU: sharp`.
- **View**: line 1 keeps the legacy board format (so click row 0 still
  maps column `x` to cell `x`), followed by the rendered grid — winning
  line cells lowercased — the match score, and a status/controls line:

  ```text
  XXXOO----  plays=5 winner=X
  x | x | x
  O | O | -
  - | - | -
  MATCH X 1 - 0 O  draws 0  round 1  first to 3  mode duo
  Round to X — N for next round
  ```

  A champion instead shows `Champion X! reset for a new match`; during a
  round the last line shows the controls (plus the CPU sharp/wobbly
  indicator in CPU mode).

Records are published as JSON with the full match state — `board`,
`plays`, `winner`, `x_wins`, `o_wins`, `draws`, `round`, `mode`,
`champion` — plus an `app_result` whose `outcome` is the champion if one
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
# Run the 27 inline `expect` tests in game/Game.roc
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
and `stdio/main.roc` (`../../examples/roc-stdio/` for line-oriented native stdio with zero ANSI ESC bytes; accepts `0`-`8`, `reset`, `state`/`board`, `records`, and `quit`/`exit`):

```sh
cd web
ROC=/path/to/roc ZIG=zig ./build.sh
# Or build and stage tic-tac-toe via the multi-app browser builder (omit `tic-tac-toe` to build all apps):
bash ../../examples/roc-web-wasm/build-apps.sh tic-tac-toe

# Native line-oriented stdio binary:
cd ../stdio
ROC=/path/to/roc bash ./build.sh
```
