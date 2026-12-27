# Roc Trio Drop world

A one-player falling-block puzzle for `id`, sharing the platform in
`../../examples/roc-world`. Pieces of three squares fall into a well six
columns wide and fourteen rows deep: a straight bar of three and a corner of
three. The next piece is drawn from a xorshift generator seeded by the host,
so every peer drops the same pieces. A piece falls one row every few host
ticks (ten at first, one fewer each level, never fewer than two); a level is
five cleared rows. When it cannot fall further it locks, every full row
clears, and the next piece appears at the top. The round is lost when a new
piece has no room. Clearing one, two or three rows at once scores 100, 300 or
500 times the level plus the round; each soft-dropped row scores 1 and each
hard-dropped row 2.

The goal, printed at the top of the well as a `GOAL:` line, is to clear 12
lines before the well fills; a `SCORE:`/`GRADE:` line tracks the score
(and any hint debt owed) throughout. Clearing them wins the round with a
letter grade (S/A/B/C from the score); a piece with no room loses it
(D/F), and `quit` forfeits it at grade F. `next` after a win deals the
next round — three more lines, a faster fall, richer clears — while
`next` after a loss or forfeit retries the round on a new well with the
fall eased a tick (up to three). `reset` and a loss retry re-deal the
round attempt-salted, so the piece order is never the one just played,
and a retry or eased win caps at grade B. A `hint` suggests a turn and
landing column for 25 points, once per piece (taken from the next points
scored if the score cannot cover it yet); unpaid hint debt is capped at
75 and survives `reset`, `quit`, `next` and restore, so it cannot be
farmed for free. When locked squares reach the top rows the view warns
`DANGER`. The view declares its buttons verbatim and state-aware —
`Buttons: [Left] [Right] [Turn] [Down] [Drop] [Hint] [Pause] [Reset] [Quit] [Help]`
at the deal, dropping a blocked move, a spent hint or a resting `Down`
rather than declaring it dead, `[Pause] [Reset] [Quit] [Help]` while
paused, `[Next] [Reset] [Help]` once the round ends — and every label is
a command the text box accepts too.

It is the starter library's falling-block witness for held-key timing
(#21553): a tap moves the piece one column, while a held key moves it once at
once, waits three ticks (the delayed auto shift) and then moves it one column
every tick (the auto repeat rate) until it is let go. Only the key pressed
last is held. The program subscribes to `time.tick` every 100 ms, so the
delay is 300 ms and the repeat 100 ms; a host whose terminal only sends key
repeats, with no key-up, can still play with taps.

Inputs are case-insensitive, and bracketed button labels (`[Left]`) work
exactly like the bare word: `a`/`left` and `d`/`right` taps, `left+`/`right+`
and `left-`/`right-` for a key going down and up, `w`/`rotate`/`turn` to turn
clockwise (nudging one column off a wall or a block when it has to),
`s`/`down` for a soft drop, `x`/`drop` for a hard drop, `hint`, `pause`,
`help`, `time.tick` events (or `tick`), `next` after the round, `reset`,
and `quit` to forfeit. Unknown, blocked or otherwise unavailable
commands are answered with a loud `ERROR: ...` notice and change nothing
but that notice.

The game returns score, lines, level, next piece, ticks and phase inside
an `id.run/v1` record. At game over the `app_result` offers the host a
self-reported points score in the default cohort. The game never uploads a
score. The host controls access to live features and asks before sharing.
The app declares `time.tick` in its manifest so the host can send gravity
events. The game core takes these as inputs and reads no clock.
A restored game returns the same record, so hosts should only offer a score
when a round ends (win or game over).

A snapshot is fixed width:
the phase, the falling piece, its turn and place, the next piece, the held
key and how long it has been held, the gravity count, the lines, the score,
the ticks, the well row by row, then the generator state and the seed, then
an additive v2 suffix (round, hint taken, hint debt), then an additive v3
suffix (attempt, ease, forfeit) only when one of those is nonzero — so a
fresh game snapshots byte-identically to the v2 form — then the notice.
Legacy snapshots without a suffix restore as round 1. One that play could
not leave (an unknown piece or key, a piece overlapping the well, a full
row left in it, a generator state or piece the seed, attempt salt and
locked-piece count do not account for, a score or tick count those locks
could not have earned, hint debt past its cap or beside a positive score,
a notice declaring its own `Buttons:` row, or a twenty-digit field past
the top of U64) restores a new game.

## Platforms, build, and test

Declared in `app.toml` (`id = "trio-drop"`, `name = "Trio Drop"`, `version = "0.1.0"`,
`primary_genre = "indie"`, `genres = ["indie", "strategy"]`, `[program] kind = "roc-world"`,
`source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/trio-drop"`):

- **Supported platforms (3):** `roc-world`, `roc-web-wasm`, `roc-stdio`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = false`, `wasm_bundle = "web/trio-drop-web.wasm"`
- **Purity & permissions:** `purity = "impure"`, `permissions = ["time.tick"]`; `game/Game.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) and `wants` returns `"{}"` when `model.phase != "play" or model.held == "pause"` and `{"v":1,"subscribe":["time.tick:100"],"requests":[]}` during active play
- **Living specifications:** conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md) (`time.tick:100` subscription matching `purity = "impure"` and `permissions = ["time.tick"]`)
- **Tests & build scripts:** 77 inline `expect` tests in `game/Game.roc`; `stdio/main.roc` wraps `Game.program` with `Inspect.stdio_resettable(Game.program)`; `program/build.sh`, `web/build.sh`, and `stdio/build.sh` (delegating to `pkgs/id/scripts/build-midway.sh`) are all checked in

```sh
# Unit tests (game/Game.roc via game/main.roc)
roc test game/main.roc

# roc-world module (program/trio-drop.wasm)
bash program/build.sh

# roc-web-wasm bundle (web/trio-drop-web.wasm)
bash web/build.sh

# roc-stdio binary
bash stdio/build.sh
```

CI builds and tests it with the pinned Roc toolchain in the `id roc game`
workflow.

For the browser fixture, run `bash web/build.sh` then `node test-web.mjs`
from this app directory. It uses the real WASM guest to check each drop,
the end-of-game record, a reset and a restored snapshot.
