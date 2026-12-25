# Roc Trio Drop world

A one-player falling-block puzzle for `id`, sharing the platform in
`../../examples/roc-world`. Pieces of three squares fall into a well six
columns wide and fourteen rows deep: a straight bar of three and a corner of
three. The next piece is drawn from a xorshift generator seeded by the host,
so every peer drops the same pieces. A piece falls one row every few host
ticks (ten at first, one fewer each level, never fewer than two); a level is
five cleared rows. When it cannot fall further it locks, every full row
clears, and the next piece appears at the top.
**Goal: clear 15 lines to win before the well tops out**; topping out loses.
Either ending is graded (S/A/B/C for a win by score, B/C/D/F for a loss by
lines cleared). The view always shows the goal, lines cleared out of 15, a
`DANGER:` line for the stack height, and a state-aware `Buttons: [...]` row
(play: `[<] [>] [Turn] [Down] [Drop] [Pause] [Hint] [Reset]`; paused:
`[Resume] [Hint] [Reset]`; ended: `[Next] [Reset] [Hint]`). Clearing one, two
or three rows at once scores 100, 300 or 500 times the level plus one; each
soft-dropped row scores 1 and each hard-dropped row 2. Gravity speeding up
every five lines is the escalating challenge.

It is the starter library's falling-block witness for held-key timing
(#21553): a tap moves the piece one column, while a held key moves it once at
once, waits three ticks (the delayed auto shift) and then moves it one column
every tick (the auto repeat rate) until it is let go. Only the key pressed
last is held. The program subscribes to `time.tick` every 100 ms, so the
delay is 300 ms and the repeat 100 ms; a host whose terminal only sends key
repeats, with no key-up, can still play with taps.

Inputs are `a`/`left`/`<` and `d`/`right`/`>` taps, `left+`/`right+` and
`left-`/`right-` for a key going down and up, `w`/`rotate`/`turn` to turn
clockwise (nudging one column off a wall or a block when it has to),
`s`/`down` for a soft drop, `x`/`drop` for a hard drop, `p`/`pause`/`resume`,
`hint` (names the lowest column and the next piece, moves nothing),
`time.tick` events (or `tick`), `reset` (retry the same seed) and `next`
(after a win or loss, a fresh well from the next seed). Every button label
works exactly as typed, bracketed (`[Drop]`) or not, in any case, and so do
the word aliases, so buttons, a text box and a terminal drive the same
commands. No command fails silently: unknown or empty input, a blocked move,
turn or soft drop, acting while paused, `next` before the ending, and acting
after the ending all leave the game untouched and set a `Notice:` line
explaining why; clearing lines, pausing, winning and losing report through
the same notice.

The game returns score, lines, level, next piece, ticks, phase, grade and goal lines inside
an `id.run/v1` record. At game over the `app_result` offers the host a
self-reported points score in the default cohort. The game never uploads a
score. The host controls access to live features and asks before sharing.
The app declares `time.tick` in its manifest so the host can send gravity
events. The game core takes these as inputs and reads no clock.
A restored game returns the same record, so hosts should only offer a score
when play reaches a win or game over.

A snapshot is fixed width:
the phase (`p` play, `o` over, `w` won), the falling piece, its turn and
place, the next piece, the held key and how long it has been held, the
gravity count, the lines, the score, the ticks, the well row by row, then
the generator state and the seed; a non-empty notice is appended after a
`|` (additive only — a legacy 154-character snapshot with no suffix still
restores, with an empty notice). One
that play could not leave (an unknown piece or key, a piece overlapping the
well, a full row left in it, or a next piece the generator did not draw)
restores a new game.

## Platforms, build, and test

Declared in `app.toml` (`id = "trio-drop"`, `name = "Trio Drop"`, `version = "0.1.0"`,
`primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"`,
`source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/trio-drop"`):

- **Supported platforms (3):** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/trio-drop-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]` (`game/Game.roc` `wants` returns `{"v":1,"subscribe":["time.tick:100"],"requests":[]}`)
- **Tests & build scripts:** 53 inline `expect` tests in `game/Game.roc`; `program/build.sh` and `web/build.sh` are checked in (`stdio/main.roc` is present, while a standalone `stdio/build.sh` script is not checked in yet)

```sh
# Unit tests (game/Game.roc via game/main.roc)
roc test game/main.roc

# roc-world module (program/trio-drop.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/trio-drop-web.wasm)
bash web/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow.

For the browser fixture, run `bash web/build.sh` then `node test-web.mjs`
from this app directory. It uses the real WASM guest to check each drop,
the end-of-game record, a reset and a restored snapshot.
