# Letter Lattice

A deterministic 4 by 4 word hunt on letter dice for Plaza on `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`. Find words of three or more
letters by chaining dice that touch, sideways or diagonally, using each die at
most once per word. Reach the level's goal — a rising share of the board's
total points — before the clock runs out to win the round.

## Controls

- Type a word of 3 to 16 ASCII letters such as `hop` to guess it.
- Or trace it: `c2`, `d3`, `d2` add dice to the path (row letter `a`–`d`, then
  column `1`–`4`), each touching the last; `enter` (or its plain-word alias
  `go`) or naming the last die again submits the path. A primary pointer
  release click JSON event (`type: "pointer"`, `event: "release"`,
  `button: "primary"`, `is_click: true`, grid coordinates `x >= 2`, `y >= 2`)
  on a die in the text board does the same as naming it. Illegal dice (reused,
  or not touching the last die) and short paths explain themselves instead of
  silently doing nothing.
- `back` (alias `takeback`) drops the last die from the path — the undo;
  `clear` empties it.
- `nudge` is the hint: for 5 seconds it names the longest unfound word's
  length, first letter, starting die and value. It is refused when 5 or fewer
  seconds remain. (It is not called `hint` because HINT is a guessable word in
  the bundled list; likewise `submit`, `finish`, `next` and `undo` stay typed
  guesses, so the aliases are words the list does not contain.)
- `tick` advances the round clock by one second, with warnings at 30 and 10
  seconds left; `end` finishes the round early.
- `new` deals the next board at the next level; `reset` (alias `restart`)
  returns to the seed's first board at level 1.
- The view ends with a declared button row —
  `Buttons: [go] [takeback] [clear] [nudge] [end] [new] [restart]` — whose
  words the host's default-controls deck, text box and terminal can all send;
  aliases canonicalise to the existing tape tokens (`go` → `enter`,
  `takeback` → `back`, `restart` → `reset`), so snapshot history, replay and
  legacy saves stay compatible.
- Commands longer than 200 UTF-8 bytes or unrecognized inputs are ignored without
  changing state.

Words in the bundled list that the board holds score 1 point for three or four
letters, 2 for five, 3 for six, 5 for seven and 11 for eight or more. A word
that is in the list but not on the board, or not in the list at all, counts as
a miss and costs 3 seconds — spraying the dictionary runs the clock out, and a
miss at 3 or fewer seconds ends the round. The round lasts 180 seconds of
ticks. The goal is a share of the board's total points that escalates with the
level: 25% on level 1, +10 points per level, capped at 75% from level 6
(level is derived from the number of boards dealt, so it needs no extra saved
state). Reaching the goal mid-round is announced and play continues for a
bigger score; finding every word ends the round at once as a perfect win. When
a round ends — by clock, by `end`, by a clock-out miss, or by completion — the
verdict (win or lose, with the goal and any shortfall) is shown along with the
board's words that nobody found, and only `new` or `reset`/`restart` continue.

## Generation

Each board number seeds a xorshift generator that rolls sixteen dice from a
64-letter bag weighted toward vowels and common consonants. The board's words
are every word of the bundled list (3,158 common English words of three to seven
letters, kept in `game/Game.roc`, with command words `new`, `end`, `back`,
`clear`, and `reset` omitted so they never read as guesses) that traces on it.
A board with fewer than fifteen words is rerolled from the next number in the
chain up to 20 attempts, so every deal has something to find. Every host
computes the same board from the same number.

## Platform contract, state, and records

`app.toml` registers `letter-lattice` (`version = "0.1.0"`,
`[program] kind = "roc-world"`, `source = "program/"`) on `/letter-lattice`
(`mode = "adapter"`) for all 8 supported platforms (`roc-world`,
`roc-web-wasm` with `wasm_bundle = "web/letter-lattice-web.wasm"`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh`) with `default_surface = "text"`, `line_mode = true`,
`purity = "pure"`, and `permissions = []`. `wants()` returns
`{"v":1,"subscribe":[],"requests":[]}`.

`records()` emits JSON with `app_id`, `seed`, `board`, `grid`, `path`,
`path_cells`, `found`, `score`, `seconds_left`, `misses`, `over`, `words_total`,
`level`, `goal`, `max_score`, `goal_reached`, `won`, `missed_words`, `message`,
`view_grid`, `hash`, `history_length`, and
`app_result` (`app_id`, `result_kind: "score"`, `players: ["player"]`,
`outcome: "in_progress" | "finished"`, `summary`). The board's word list appears
only as `missed_words` once the round is over.

`snapshot()` emits JSON `{"version":1,"seed":...,"history":[...],"hash":"..."}`
holding the seed, every accepted canonical command, and the state hash.
`restore()` replays `history` from `init(seed)` and falls back to `init(0)` if
any field, version, replay step, or hash check fails.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/letter-lattice/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/program/build.sh
node pkgs/id/apps/letter-lattice/test-web.mjs
```

`game/Game.roc` includes 21 inline `expect` tests, covering among other things
alias canonicalisation, nudge hints, goal/win/lose verdicts, play to
completion and on to the next level, low-time warnings, clock-out misses, and
snapshot roundtrips including a legacy-format save. The build scripts emit
`web/letter-lattice-web.wasm`, `stdio/letter-lattice-stdio`, and
`program/letter-lattice.wasm`; `test-web.mjs` plays random sessions on five
seeds, finds every word on each board, runs the clock out, deals new boards and
tries illegal input, comparing the browser build with an independent JavaScript
port after every command.
