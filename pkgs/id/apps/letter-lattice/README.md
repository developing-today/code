# Letter Lattice

A deterministic 4 by 4 word hunt on letter dice for Plaza on `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`. Find words of three or more
letters by chaining dice that touch, sideways or diagonally, using each die at
most once per word.

## Controls

- Type a word of 3 to 16 ASCII letters such as `hop` to guess it.
- Or trace it: `c2`, `d3`, `d2` add dice to the path (row letter `a`–`d`, then
  column `1`–`4`), each touching the last; `enter` or naming the last die again
  submits the path. A primary pointer release click JSON event (`type: "pointer"`,
  `event: "release"`, `button: "primary"`, `is_click: true`, grid coordinates
  `x >= 2`, `y >= 2`) on a die in the text board does the same as naming it.
- `back` drops the last die from the path; `clear` empties it.
- `tick` advances the round clock by one second; `end` finishes the round early.
- `new` deals the next board; `reset` returns to the seed's first board.
- Commands longer than 200 UTF-8 bytes or unrecognized inputs are ignored without
  changing state.

Words in the bundled list that the board holds score 1 point for three or four
letters, 2 for five, 3 for six, 5 for seven and 11 for eight or more. A word
that is in the list but not on the board, or not in the list at all, counts as
a miss. The round lasts 180 seconds of ticks; when it ends, the board's words
that nobody found are shown, and only `new` or `reset` continue.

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
`missed_words`, `message`, `view_grid`, `hash`, `history_length`, and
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

`game/Game.roc` includes 14 inline `expect` tests. The build scripts emit
`web/letter-lattice-web.wasm`, `stdio/letter-lattice-stdio`, and
`program/letter-lattice.wasm`; `test-web.mjs` plays random sessions on five
seeds, finds every word on each board, runs the clock out, deals new boards and
tries illegal input, comparing the browser build with an independent JavaScript
port after every command.
