# Roc Mancala world

Mancala against a CPU rival playing O — a Roc world program for `id`, played
by the Kalah rules and sharing the platform in `../../examples/roc-world`.
Each side has six pits of four seeds and a store; X's row runs along the
bottom and O's along the top. **Goal: bank 25+ seeds, more than your rival**
(the view's `GOAL:` line tracks the stores, round, series wins and CPU
depth; a `DANGER:` line appears when the side to move is well behind, the
rival is near 25, or the rival can bank a big capture next turn).

The view ends with a declared buttons row, e.g.
`Buttons: [Pit 1] [Pit 2] [Pit 3] [Pit 4] [Pit 5] [Pit 6] [Hint] [Duo] [Reset] [Help]`
at the start, and `Buttons: [Next] [Reset] [Help]` once a game is finished.
Only labels that work in that state are declared: pit buttons cover the
mover's non-empty pits, `[Duo]`/`[CPU]` appears only before the first move,
and `[Hint]` disappears once the round's hints are spent. Every label works
sent back as input, bracketed or not. Commands are case-insensitive and
canonicalised before dispatch, with word aliases: a pit as `3`, `pit 3`,
`pit3` or `move 3` (counted in sowing order), plus `hint`, `help` (or `?`),
`reset`/`restart`, `next`/`rematch`/`continue`, and `duo`/`hotseat`/`cpu`/
`solo`/`v` to switch the opponent before move 1. The mover can also click a
pit: a click-classified primary pointer `release` on a pit of their own row
(row 2 of the view for X, row 0 for O, three cells per pit) plays it.
Unknown commands, extra words (`hint please`), empty or opponent pits, and
moves after the game ends are refused with a visible `Notice:` line and
consume no turn.

The seeds are sown one per pit counter-clockwise, skipping the opponent's
store. A last seed in the mover's own store earns another turn, and a last seed
in one of the mover's empty pits captures it and the pit opposite, if that pit
holds seeds. When either row runs out, both sides bank what is left on their
own row and the bigger store wins, or it is a draw; the result carries a grade
from the margin and hints used. `hint` shows a searched best move, at most 3
per round (re-asking in the same position is free; hints lower the grade).
`reset` replays the same round with the same setup (mode, CPU depth, series
wins kept); `next` after a finished game starts the next round, deepening
the CPU minimax (3, 5, then 6 plies) while preserving the setup.

It is the starter library's Mancala witness for turn-taking over shared state
(#21553): seeds travel around the whole board from one move, and a move that
ends in the mover's store keeps the turn, so every peer has to apply the same
sowing, capture and extra-turn rules to agree.

Records are published as JSON: `{"pits": [4, ...], "turn": "O", "plays": 3,
"winner": "", "mode": "cpu", "round": 1, "wins_x": 0, "wins_o": 0,
"hints_used": 0, "score": 0}` with an `app_result` block, so
`id world records` and `id world mirror` show the board and can replicate it
peer-to-peer. A snapshot is the side to move (`X`, `O`, or `-` once the game
is over), the fourteen counts as two digits each, the move count, the mode
letter and the round/wins digits — byte-identical to earlier snapshots — plus
an additive `h…` suffix carrying hints used, the hint pit, the notice code,
and round/wins as two digits each (cross-checked against the legacy digits,
so tampering is caught). Older snapshots, with or without the mode suffix,
still restore. One that play could not leave (seeds other than 48, a side to
move when a row is empty, a finished game with seeds still in the pits, or an
out-of-range/inconsistent suffix) restores a new game; a CPU-mode snapshot
with O to move is normalised by letting the CPU move.

## Platforms, build, and test

`app.toml` declares `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
(`default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/mancala-web.wasm"`,
`route = "/mancala"`, `purity = "pure"`, `permissions = []`). `game/Game.roc` contains 88 `expect` tests and `stdio/main.roc` contains 7 `expect` tests (95 total).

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
