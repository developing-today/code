# Glass Orchard

Amber (A) and Blue (B) share a five-by-five orchard. Each takes six turns to lay translucent glass over pairs of fruit. The number on each fruit is its value. Only the top color earns those points, so covering fruit steals it from whoever held it. The player with the higher total after turn 12 wins. Equal scores draw. The view states this goal and the danger (a cover steals both fruits; a rack flips only when used; edge panes are rejected) on every turn.

## Play

Move the brackets with the bracketed buttons, which are the exact commands: `[left]` `[right]` `[up]` `[down]` `[pane-x]` `[pane-z]` `[hint]`, plus `[pair]`/`[cpu]` before play and `[next]`/`[reset]` when they can act. Capitalised and upper-case spellings work too, as do the short aliases: WASD moves, `x`/`z` (or Enter/Space) place, `p` pairs, `h` hints, `n` is next and `r` is reset. The brackets mark the first fruit. Each rack shows the direction and cell number of the second fruit. A dash means the pane would cross the edge.

- **X** takes a pane from the first rack, alternating between right and diagonally down-right.
- **Z** takes a pane from the second rack, alternating between down and diagonally down-left.

The unused rack stays as it was. Covering your own fruit again can change your opponent's options without changing your score. Try **X** on the first turn and **Z** on the second without moving. Blue takes the corner and the fruit below it for three points. Amber keeps the two points to the right.

Every rejected input — an edge pane or cursor move, an unknown command, acting out of turn, pairing or summoning the cpu after play starts, `next` before the harvest, a locked reset — sets a notice in the view saying why, and leaves the board, racks and cursor unchanged. An edge pane does not flip its rack.

`[hint]` moves the cursor to the start of the best pane (the placement leaving the mover furthest ahead) and reveals that pane; the best pane is not shown before a hint is pressed. Each hint raises the grade bar. At the harvest the match is graded S/A/B/C/D from the winning margin, less one point per hint and two points per round past the first; a draw is D.

## Share a match

Share the controls for hotseat play — in hotseat anyone can move or reset, and the view says so. To claim separate seats in a shared world, press `[pair]` before play as Amber and `[pair]` from another participant as Blue. Only the active seat can steer or place. The host supplies positive, stable participant IDs. A disconnected player needs the same ID to resume. While waiting for Blue, Amber may steer and hint but not place, may press `[cpu]` to face the cpu instead, or `[reset]` to cancel the pairing and return to hotseat; nobody else can summon the cpu or reset for them. `[cpu]` before play (from hotseat or a waiting lobby) makes the cpu Blue; only Amber can play or reset that match, including mid-match.

Send `reset` to replay the current round with the same seats; before any move, `reset` instead clears the setup back to hotseat. In paired play only a seat can reset, and only before play or after harvest — a mid-match paired reset is rejected with a notice. After the harvest, `[next]` starts a rematch with the same seats: the round advances, both racks start in the opposite shape (even rounds start slanted), and the grade bar rises by two points of margin per round. A stranger cannot reset or start the rematch in a paired or cpu match.

Hosts queuing moves can send one event containing the turn (1 to 12), rack (`x` or `z`, either case) and absolute cell (0 to 24, left to right from the top row). For example, `1x0` followed by `2z0` plays the opening above. Numbered moves ignore cursor drift and reject stale or future turns, including a retry after control returns to the same seat, with a notice naming the required form. Use plain keys for live input only. Clear queued moves between matches because turn numbers restart.

A version 2 checkpoint holds both seat IDs, the cursor, up to twelve placements, the round, the hint count and the current notice. Replay rebuilds the racks (including an even round's slanted start), visible layers and totals, and only notices the game itself can set are accepted back. Version 1 checkpoints (seat IDs, cursor and placements only) still restore, as round 1 with no hints and no notice. On a fresh board, play `xzdxzsxzdxzsxzdxz` one key at a time for a Blue win, 18 to 2 (grade S). For an Amber win, send the numbered moves `1z7 2x0 3z8 4x0 5z3 6x5 7z18 8x5 9z16 10x10 11z13 12x10` for 23 to 17 (grade A, or B if a hint was used first).

## Platforms & Capabilities

`app.toml` declares the runtime contract for `glass-orchard` (`id = "glass-orchard"`, `version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`, web adapter route `/glass-orchard`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & input mode:** `default_surface = "text"`, `line_mode = true`
- **WebAssembly bundle:** `web/glass-orchard-web.wasm`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["players"]`
- **Host capability subscription (`wants`) & tests:** `game/Game.roc` unconditionally emits `{"v":1,"subscribe":["players"],"requests":[]}` and defines 32 `expect` checks.

Build each target from `pkgs/id` using `bash apps/glass-orchard/program/build.sh`, `bash apps/glass-orchard/web/build.sh`, and `bash apps/glass-orchard/stdio/build.sh`.
