# Letter Lattice

A deterministic 4 by 4 word hunt on letter dice for Plaza on `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`. Find words of three or more
letters by chaining dice that touch, sideways or diagonally, using each die at
most once per word. Reach the level's goal — a rising share of the board's
total points — before the clock runs out to win the round. Past the goal,
keep going for a better grade (S/A/B/C/D/F).

## Controls

- Type one word of 3 to 16 ASCII letters to guess it. One command per line:
  extra words or other junk change no game state and explain themselves.
- Or trace it: die names (row letter `a`–`d`, then column `1`–`4`) add dice
  to the path, each touching the last; `enter` (or its plain-word alias
  `go`) or naming the last die again submits the path. A primary pointer
  release click JSON event (`type: "pointer"`, `event: "release"`,
  `button: "primary"`, `is_click: true`, grid coordinates `x >= 2`, `y >= 2`)
  on a die in the text board does the same as naming it. Illegal dice (reused,
  or not touching the last die) and short paths explain themselves instead of
  silently doing nothing.
- `back` (alias `takeback`) drops the last die from the path — the undo;
  `clear` empties it.
- `nudge` is the hint: it names the longest unfound word's length, first
  letter, starting die and value. At most three nudges per board; the cost
  escalates with every nudge taken since the last won board (5s, 10s, 15s,
  20s, then 25s), so restarting or losing cannot farm cheap hints — only
  winning a board resets it. A nudge is refused when its cost would run the
  clock out, and a refused nudge is not charged. (It is not called `hint`
  because HINT is a guessable word in the bundled list; likewise `submit`,
  `finish`, `next` and `undo` stay typed guesses, so the aliases are words
  the list does not contain.)
- `tick` advances the round clock by one second, with warnings at 30, 10 and
  5 seconds left and a DANGER flag on the status line inside 30 seconds;
  `end` finishes the round early.
- Every deal after the first is a **fresh board**, never a replay of a board
  that was probed, nudged or revealed: `restart` (aliases `reset`, `retry`,
  `replay`) retries the same level on a fresh board; `new` advances one
  level after a win, retries the same level after a loss, and skips to the
  next, harder level mid-round. Non-winning deals carry clock debt: the
  fresh board's clock shrinks by 15 seconds per consecutive non-winning
  deal (165s, 150s, …, floored at 90s) until a board is won, so fishing
  for an easy board or wiping probe/nudge costs is paid for in time.
- `?` (alias `rules`) shows the rules; mid-round it reveals nothing about
  the board's words.
- The view ends with a state-aware declared button row, `Buttons: [...]`:
  while playing, every die that can legally extend the path (`[a1]` …
  `[d4]` on an empty path), then only the actions that do something right
  now — `[go]` once the path can submit, `[takeback]`/`[clear]` once it
  holds a die, `[nudge]` while one is left and affordable, then `[end]`
  `[new]` `[restart]` `[?]`. When the round is over the row is just
  `[new] [?]`. Every token is an exact accepted command (bracketed or
  plain), so a round can be won on buttons alone (trace words with the
  dice, `[go]`, `[end]`) or lost with `[end]`, and the row never names a
  word or an illegal die. Aliases canonicalise to tape tokens (`go` →
  `enter`, `takeback` → `back`, `restart` → `reset`); a deal records how
  it was reached (`new` after a win, `onward` after a loss, `forfeit` for
  a mid-round skip, `reset` for a restart) so level, clock debt and nudge
  cost all replay from the snapshot history.
- Commands longer than 200 UTF-8 bytes change nothing (an oversized pointer
  payload is ignored silently, other oversized junk explains itself), as do
  non-die pointer events.

Words in the bundled list that the board holds score 1 point for three or four
letters, 2 for five, 3 for six, 5 for seven and 11 for eight or more, and a
find refunds clock: 2 seconds typed, 3 seconds traced, never past the clock
the board started with. A word that is in the list but not on the board, or
not in the list at all, counts as a miss and costs 3 seconds — spraying the
dictionary runs the clock out, and a miss at 3 or fewer seconds ends the
round. The first board's round lasts 180 seconds of ticks (debt boards
start shorter, see above). The goal is a share of the board's total points
that escalates with the level: 25% on level 1, +10 points per level, capped
at 75% from level 6 (level, debt and nudge cost are all derived from the
canonical command history, so they need no extra saved state). Reaching the
goal mid-round is announced and play continues for a bigger score; finding
every word ends the round at once as a perfect win. Grades: S for clearing
90% of the board's points unaided (no nudges on the board, no clock debt;
a hinted or debt-board perfect grades A), A at 75%, B at 50%, C for a plain
goal win, D for half the goal, F below that — and a finished loss caps at
D however close it got. When a round ends — by clock, by `end`, by a
clock-out miss, or by completion — the verdict (win or lose, with the goal
and any shortfall) is shown along with the board's words that nobody found,
and only `new` (or `restart`) deals a fresh board onward.

## Generation

Each board number seeds a xorshift generator that rolls sixteen dice from a
64-letter bag weighted toward vowels and common consonants; different seeds
deal different boards (seed 0 is the original legacy board). The board's
words are every word of the bundled list (3,158 common English words of
three to seven letters, kept in `game/Game.roc`, with command words `new`,
`end`, `back`, `clear`, and `reset` omitted so they never read as guesses)
that traces on it. A board with fewer than fifteen words is rerolled from
the next number in the chain up to 20 attempts, settling for the richest
board seen, so every deal has something to find. Every host computes the
same board from the same number.

## Platform contract, state, and records

`app.toml` registers `letter-lattice` (`name = "Letter Lattice"`,
`version = "0.1.0"`, `primary_genre = "indie"`, `genres = ["indie", "strategy"]`,
`[program] kind = "roc-world"`, `source = "program/"`) on `/letter-lattice`
(`mode = "adapter"`) for all 8 supported platforms (`roc-world`,
`roc-web-wasm` with `wasm_bundle = "web/letter-lattice-web.wasm"`,
`roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and
`roc-ssh`) with `default_surface = "text"`, `line_mode = true`,
`purity = "pure"`, and `permissions = []`. `wants()` returns `{}`.

`records()` emits JSON with `app_id`, `seed`, `board`, `grid`, `path`,
`path_cells`, `found`, `score`, `seconds_left`, `misses`, `over`,
`words_total`, `level`, `goal`, `max_score`, `goal_reached`, `won`, `grade`,
`hints_used` (since the last won board), `hints_on_board`, `hint_cost`
(0 when the board's nudge cap is reached), `debt`, `clock_cap`, `buttons`
(the current Buttons row), `missed_words`, `message`, `view_grid`, `hash`,
`history_length`, and `app_result` (`app_id`, `result_kind: "score"`,
`players: ["player"]`, `outcome: "in_progress" | "finished"`, `summary`).
The board's word list appears only as `missed_words` once the round is over.

`snapshot()` emits JSON `{"version":1,"seed":...,"history":[...],"hash":"..."}`
holding the seed, every accepted canonical command, and the state hash.
`restore()` replays `history` from `init(seed)` — so a restored state is
always one reachable by playing those commands — and falls back to
`init(0)` if any field, version, replay step, or hash check fails; legacy
snapshots with only the original tokens still restore.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/letter-lattice/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/letter-lattice/program/build.sh
node pkgs/id/apps/letter-lattice/test-web.mjs
```

`game/Game.roc` includes 31 inline `expect` tests, covering among other
things alias canonicalisation, state-aware buttons with a button-only win
and loss, escalating capped nudges whose cost survives restart and loss,
the closed reveal/probe oracle (fresh boards on a debt clock), win
escalation versus loss easing, all six grades with the loss cap, find
clock bonuses, junk/extra-argument refusal, goal/win/lose verdicts, play
to completion and on to the next level, low-time warnings, clock-out
misses, and snapshot roundtrips including a legacy-format save and a
tampered-history refusal. The build scripts emit
`web/letter-lattice-web.wasm`, `stdio/letter-lattice-stdio`, and
`program/letter-lattice.wasm`; `test-web.mjs` plays random sessions on five
seeds (typed and traced words, clicks, nudges, junk, deals, the clock),
finds every word on each board, wins and loses on button tokens alone,
runs the clock out, deals new boards and tries illegal input, comparing
the browser build's records and exact view with an independent JavaScript
port after every command.

## Host ABI & Platform Contracts

- **Canonical ABI specs**: [roc-world/ABI.md](../../examples/roc-world/ABI.md) (native `roc-world` host ABI) and [roc-web-wasm/ABI.md](../../examples/roc-web-wasm/ABI.md) (browser WASM host ABI).
- **Platform bindings**:
  - `program/main.roc` — binds `Game.program` to the `roc-world` platform.
  - `web/main.roc` — binds `Game.program` to the `roc-web-wasm` platform (`wasm_bundle = "web/letter-lattice-web.wasm"`).
  - `stdio/main.roc` — binds `Game.stdio_program` to the `roc-stdio` platform.
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`)**:
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"`, `permissions = []`.
  - `wants` (`game/Game.roc:669-670`) returns `"{}"` unconditionally (`wants = |_model| "{}"`), matching `purity = "pure"` and `permissions = []` with zero runtime ABI drift.
