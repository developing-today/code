# Roc Backgammon world

A two-player Backgammon world program for `id`, sharing the platform in
`../../examples/roc-world`. X moves its fifteen checkers from point 24 down to
point 1 and bears them off past point 1; O moves the other way, from point 1
up to 24. Each turn starts with a roll of two dice, and each die moves one
checker that many points; doubles give four moves. A checker cannot land on a
point held by two or more of the other side's checkers, and landing on a lone
one hits it to the bar. A side with a checker on the bar has to bring it back
in first (X enters on 25 minus the die, O on the die's point). Once all of a
side's checkers are home (points 1-6 for X, 19-24 for O) it bears off with the
exact die, or with a higher die when no checker sits further from home. When
no move is left the turn passes on its own, and the view notes who could not
move. The first side to bear off all fifteen wins a single game, a gammon if
the other side has borne off none, or a backgammon if that side also still
has a checker on the bar or in the winner's home board.

Two simplifications: there is no doubling cube, and a player is not made to
use both dice when only one of them can be played.

Inputs are `roll`, a move written as `from/to` (`24/18`, `bar/22`, `3/off`),
`cpu`, `hint`, `undo`, `next` (or `rematch`), and `reset`. While moving, the
view lists every legal move in that form. `cpu` toggles a solo mode in which
the CPU plays O greedily and deterministically (bear off, hit a blot, make a
point, stack, then advance the furthest checker), playing its whole turn
inside the update that hands it over, so at rest it is X to move or the game
is over. `hint` names that same greedy pick for the side to move (or `roll`)
without playing it. `undo` takes back to the start of the current turn --
the checkpoint taken when the turn was rolled, so re-rolling gives the same
dice; against the CPU it takes back the whole round. After a win, `next`
starts the next game of the match from a fresh seed drawn from the
generator, keeping the match points (single 1, gammon 2, backgammon 3) and
the cpu setting; `reset` starts a fresh match at the original seed and
clears the points (keeping the cpu setting). Illegal or mistimed inputs
leave the board untouched and set a notice line saying what was wrong
(`! roll first`, `! not a legal move here`, `! game over - next for a
rematch`, and so on) instead of vanishing silently.

The view's button row (row 6) is `[roll] [cpu] [reset] [hint] [undo] [next]`,
and below the status it carries a goal/leader line: the goal (bear off 15),
who leads on pip count with both pip counts (167 each at the start, lower
is ahead), the match score, the winner's grade at a win (S backgammon, A
gammon, B/C/D for a single win by how much the loser bore off), and a
`DANGER` flag when a side is within three checkers of bearing off.
Click-classified primary pointer `release`s work too: on the row-6 buttons,
then on a point (rows 0-1 are points 13-24 and rows 2-3 are points 12-1, four
columns a point) or on `bar` in row 4 to pick a checker that can move, and on
a point or `off` in row 4 to move it there.

It is the starter library's Backgammon witness for seeded randomness under a
full rule set (#21553): the dice come from a xorshift generator seeded by the
host and kept in the state, so a replayed journal or a restored snapshot
rolls exactly the same dice, hits the same blots and bears off the same
checkers on every peer.

Records are published as JSON: the dice left, whose turn it is, the phase,
the legal moves, the bar and borne-off counts, the winner and how it won,
the cpu setting, pip counts, leader, match score, grade, notice code, and
an `app_result` block of kind `match`. A snapshot starts with the legacy
fixed-width form: the side to move, the phase, who last could not move, the
dice, both sides' checkers on every point, the bars, the borne-off counts,
the picked checker, then the generator state and the seed, plus a trailing
`1` when cpu is on. Match points, a notice, or an undo checkpoint append an
additive suffix (cpu digit, `;`, both point totals, the notice digit, `;`,
then the checkpoint snapshot verbatim; checkpoints are themselves
checkpoint-free). A snapshot with none of those extras is byte-for-byte the
legacy form, and legacy snapshots restore with cpu off, no points, no
notice and nothing to undo. One that play could not leave (not fifteen
checkers a side, a point shared by both sides, dice before a roll, no move
left while moving, a winner short of fifteen off, or a checkpoint that is
not itself a canonical snapshot) restores a new game.

## Platforms, build, and test

`app.toml` declares `[app]` (`id = "backgammon"`, `name = "Backgammon"`,
`version = "0.1.0"`, `primary_genre = "board"`, `genres = ["board", "strategy"]`),
`[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]`
(`mode = "adapter"`, `route = "/backgammon"`), and `[platforms]`
(`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/backgammon-web.wasm"`,
`purity = "pure"`, `permissions = []`; `game/Game.roc` implements `wants = |_model| "{}"`).
All 60 `expect` tests live in `game/Game.roc` (`stdio/main.roc` is present;
a standalone `stdio/build.sh` script is not checked in yet).

```sh
# Unit tests (game/Game.roc via game/main.roc)
roc test game/main.roc

# roc-world module (program/backgammon.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/backgammon-web.wasm)
bash web/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.
