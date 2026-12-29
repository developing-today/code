# Roc Mancala world

Mancala against a CPU rival playing O — a Roc world program for `id`, played
by the Kalah rules and sharing the platform in `../../examples/roc-world`.
Each side has six pits and a store; X's row runs along the bottom and O's
along the top. The init seed picks one of three symmetric starting layouts
(seed 0 is the classic four seeds per pit; the others mirror `3 4 5 3 4 5`
or `5 4 3 5 4 3` on both rows), preserved across reset and next. Mancala is
perfect information and the CPU searches only the visible board,
deterministically — there is no hidden state to peek at. **Goal: bank 25+
seeds, more than your rival.** The view always shows `GOAL:` (stores, round,
series wins, CPU depth), `DANGER:` (the rival near 25, a big store deficit,
a big capture the rival can bank next turn, or `none`), `SCORE:` (stores,
series wins, hint/reset debt) and `GRADE:` (in-progress debt, then the
final letter).

The view ends with a declared buttons row, e.g.
`Buttons: [Pit 1] [Pit 2] [Pit 3] [Pit 4] [Pit 5] [Pit 6] [Hint] [Duo] [Reset] [Help]`
at the start, and `Buttons: [Next] [Reset] [Help]` once a game is finished.
Only labels that work in that state are declared: pit buttons cover the
mover's non-empty pits, `[Duo]`/`[CPU]` appears only before the first move,
`[Hint]` disappears once the round's hints are spent, and `[Reset]`
disappears once the round's resets are spent. Every label works verbatim
sent back as input, bracketed or not. Commands are case-insensitive and
canonicalised before dispatch, with word aliases: a pit as `3`, `pit 3`,
`pit3` or `move 3` (counted in sowing order), plus `hint`, `help` (or `?`),
`reset`/`restart`, `next`/`rematch`/`continue`, and `duo`/`hotseat`/`cpu`/
`solo`/`v` to switch the opponent before move 1. The mover can also click a
pit: a click-classified primary pointer `release` on a pit of their own row
(row 2 of the view for X, row 0 for O, three cells per pit) plays it.
Unknown commands (including `undo` — there is no undo), extra words
(`hint please`), empty or opponent pits, and moves after the game ends are
refused with a loud `ERROR:` line that changes nothing but the notice and
consumes no turn.

The seeds are sown one per pit counter-clockwise, skipping the opponent's
store. A last seed in the mover's own store earns another turn, and a last seed
in one of the mover's empty pits captures it and the pit opposite, if that pit
holds seeds. When either row runs out, both sides bank what is left on their
own row and the bigger store wins, or it is a draw; the result carries a grade
from the margin, hints used and resets spent. `hint` shows a
shallow-searched move (two plies, deliberately weaker than the CPU's 3–6, so
it is a nudge not an oracle), at most 3 per round (re-asking in the same
position is free; hints lower the grade). `reset` replays the same round
with the same setup, at most 3 per round; resets lower the grade, and
replaying a finished round voids that round's series point until it is
re-earned, so wins cannot be farmed by replaying. `next` after a finished
game starts the next round (resets replenished), deepening the CPU minimax
(3, 5, then 6 plies) while preserving the setup, easing one ply for the
round after the CPU wins.

It is the starter library's Mancala witness for turn-taking over shared state
(#21553): seeds travel around the whole board from one move, and a move that
ends in the mover's store keeps the turn, so every peer has to apply the same
sowing, capture and extra-turn rules to agree.

Records are published as JSON: `{"pits": [4, ...], "turn": "O", "plays": 3,
"winner": "", "mode": "cpu", "round": 1, "wins_x": 0, "wins_o": 0,
"hints_used": 0, "resets": 0, "variant": 0, "ease": 0, "score": 0}` with an
`app_result` block, so
`id world records` and `id world mirror` show the board and can replicate it
peer-to-peer. A snapshot is the side to move (`X`, `O`, or `-` once the game
is over), the fourteen counts as two digits each, the move count, the mode
letter and the round/wins digits — byte-identical to earlier snapshots — plus
additive suffixes: `h…` carrying hints used, the hint pit, the notice code
mod 10, and round/wins as two digits each, then `r…` carrying resets spent,
the seed variant, the ease flag and the full notice code (all cross-checked
against the legacy digits, so tampering is caught and reset debt cannot be
shed by reloading). Older snapshots, with or without the mode suffix and
with only the `h…` suffix, still restore with the newer fields defaulted.
One that play could not leave (seeds other than 48, more than 9999 plays, a
side to move when a row is empty, a finished game with seeds still in the
pits, series wins past the round, or an out-of-range/inconsistent suffix)
restores a new game; a CPU-mode snapshot with O to move is normalised by
letting the CPU move.

## Platforms, build, and test

`app.toml` declares `id = "mancala"`, `name = "Mancala"`, `version = "0.1.0"`,
`primary_genre = "board"`, `genres = ["board", "strategy"]`,
`[program] kind = "roc-world"` (`source = "program/"`),
`[interfaces.web] mode = "adapter"` (`route = "/mancala"`), and
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
(`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/mancala-web.wasm"`,
`purity = "pure"`, `permissions = []`; `game/Game.roc:563` returns `wants = |_model| "{}"`).
`game/Game.roc` contains 106 `expect` tests and `stdio/main.roc` contains 7 `expect` tests (113 total).

```sh
# Unit tests (game/Game.roc via game/main.roc)
roc test game/main.roc

# roc-world module (program/mancala.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/mancala-web.wasm)
bash web/build.sh

# native roc-stdio binary (stdio/mancala-stdio)
bash stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow's board-games job.

## Run

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module program/mancala.wasm
id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada
id world join HOST_NODE --capability TOKEN       # then: /input 33  (sows the mover's third pit)
```
