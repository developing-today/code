# Doubling Cube Drills

Backgammon doubling cube drills targeting all eight `app.toml` platforms
(`roc-world`, `roc-web-wasm`, line-oriented `roc-stdio`, `roc-html`,
`roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`; #26258). The existing backgammon app has no cube,
so this app trains the cube decision on its own, with no checker play.

Each drill shows ten positions. Both sides have a few checkers left on
their home boards, so no gammons are possible. You are on roll with the
cube centered at 1, playing for money, and you answer one of:

- `nd`: no double.
- `dt`: double, and the opponent should take.
- `dp`: double, and the opponent should pass.

After each answer the review shows whether you were right, the exact
equities and one sentence on why: ND (play on with the cube centered), D/T
(double and take, so the opponent owns the cube at 2) and D/P (always
+1.000). The current position never shows its equities or answer, and the
pip-race line is neutral. Scoring is 100 points per right answer plus 25
per best-streak step, minus debt; a wrong answer resets the streak.

Level 1 is ten positions, eight or more right to pass. `next` after a
finished drill escalates through 12, 15, 18 and 20 positions (pass marks
10, 12, 15 and 16), then holds at level 5. Grades run S (perfect), A, B
(pass), C, D, E and F, all reachable at every level.

Debt is the anti-farming cost: a `hint` adds 30 (once per position, five
per drill; it gives checker counts and the decision rule, never the
equities), `undo` adds 50 and keeps spent hints spent, and re-dealing a
drill already in progress (`restart` or `new <seed>`) adds 40. Debt is
capped at 600, survives `restart`, `new`, `next` and `quit`, is deducted
from points without being erased by the floor at zero, and any debt caps
the grade at B — so undoing or restarting after a revealed answer cannot
farm an S. `quit` ends the drill as a final loss (grade F); neither
`undo` nor an answer unlocks it, and unanswered positions stay hidden.

## Equities

The bank holds 30 positions, and every decision is clear by at least 0.030
between the right answer and the next best. The equities
are exact for money play: a full search over every roll, every legal move
and every cube state (centered, owned, or held by the opponent), with both
sides choosing their best move and cube action. The bank stores them in
thousandths of a point, and the right answer follows from them. The browser
test recomputes every equity it meets with its own search.

## Deals

The seed picks the drill's distinct positions and their order. The same
seed and level always deal the same drill; seed 0 deals the legacy drill,
and seeds a shuffle-modulus apart no longer deal copies. `restart` repeats
the same seed and level, `new <seed>` keeps the level, and `next` deals a
jumped seed at the next level; debt carries through all three.

## Controls

Every view starts with a state-aware Buttons row whose labels are the
exact typed commands, for example `Buttons: [nd] [dt] [dp] [hint] [quit]`
at the start, `[undo]` and `[restart]` joining once they apply, and
`Buttons: [next] [restart]` when the drill is over. The same row works on
the default controls, in the text box and in the Quake terminal.

| Surface     | Action                                                                                             |
| ----------- | -------------------------------------------------------------------------------------------------- |
| stdio, text | Buttons verbatim: `nd`, `dt`, `dp`, `hint`, `undo`, `restart`, `quit`, `next` (case-insensitive)   |
| stdio, text | Also `1`/`2`/`3`, `no double`, `double, take`, `double, pass`, `z` for undo, `reset`, `new <seed>` |
| web, world  | A primary click on row `y` 0 presses the Buttons row left to right (`x` 0 is the first button)     |

Button clicks alone can win, lose, quit, and move on to the next drill.
The board lists points 6 to 1 from left to right with the number of
checkers on each and both pip counts. A refused command (unknown words,
extra-arg junk, an unavailable button, an off-button click, an answer
after the drill ends) shows a notice and changes nothing else.

## State

`snapshot` holds the seed, the answers and the score and streaks, plus
additive level, debt, hints, hinted, quit and notice fields; legacy
snapshots without them restore as level 1 with no debt or hints. `restore`
re-deals and replays the answers, and restores a fresh seed-zero drill if
an answer is not canonical (`nd`/`dt`/`dp`), a field is outside its
reachable bounds, or the score or streaks disagree. `records` shows the
current position without its equities or answer, every answered position
with its equities, the right answer and your verdict, and the level, pass
mark, debt, hints, quit flag, grade and points.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/cube-drills/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/cube-drills/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cube-drills/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/cube-drills/stdio/build.sh
node pkgs/id/apps/cube-drills/test-web.mjs
```

All game rules live in `game/Game.roc`; the three entrypoints only expose it.

## Manifest metadata

Declared in `app.toml` (`id = "cube-drills"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/cube-drills"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/cube-drills-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc:535-536` defines `wants = |_model| "{}"`; see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))
- **Tests:** 35 inline `expect` tests in `game/Game.roc` (`roc test game/main.roc`)

Second arcade pass: verbatim state-aware Buttons row in every phase (typed and clickable), refusal notices, paid capped-debt hints, debt-charged undo/re-deal with an S/A grade cap, final `quit`, escalating `next` levels, S–F grades, seed-variant mixing with the seed-0 legacy drill preserved, and reachable-bounds snapshot validation with legacy snapshots preserved.

## Host ABI & Platform Contracts

- **`roc-world` ABI ([`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md)):** `program/main.roc` exposes `Game.program` (`game/Game.roc:65`; `[program] kind = "roc-world"`, `source = "program/"`).
- **`roc-web-wasm` ABI ([`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md)):** `web/main.roc` exposes `Game.program` (`game/Game.roc:65`; `wasm_bundle = "web/cube-drills-web.wasm"`, web adapter route `/cube-drills`).
- **`roc-stdio` target:** `stdio/main.roc` exposes `Game.stdio_program` (`game/Game.roc:71`; `default_surface = "text"`, `line_mode = true`), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capability & purity contract:** `app.toml` declares `purity = "pure"` and `permissions = []`, matching `wants = |_model| "{}"` at `game/Game.roc:535-536` (see [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md); zero runtime ABI drift).
