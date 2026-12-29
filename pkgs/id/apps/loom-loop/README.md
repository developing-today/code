# Loom Loop

Loom Loop is a six-level arcade campaign over strand crossings. Each level
hides its target weave: the view never prints the goal pattern, and the only
feedback is how many crossings currently match it — reported after every
weave with the change (`+1` / `-1` / `no change`) and the moves left. Every
weave costs one move from the level's budget, clearing a level banks points
for the moves left over, and running out of moves ends the attempt —
retrying the level keeps the score banked so far. A hint names the first
wrong crossing for two moves, and `next` (pressed twice to confirm) skips a
level for 30 points and no bonus, so a stuck player is never at a dead end.
Clearing all six levels wins the campaign; from the win screen `next` (or
`enter`/`space`) starts the next seed's campaign. The seed is normalized
modulo 100; an odd seed flips every target crossing over <-> under, and
seed + 1 always flips the parity, so consecutive campaigns play mirrored.
The pure Roc game package is shared by the ID world, browser WASM and
line-oriented host.

| Level | Stage          | Crossings | Move budget |
| ----- | -------------- | --------- | ----------- |
| 1     | Apprentice     | 3         | 10          |
| 2     | Journeyman     | 4         | 12          |
| 3     | Weaver         | 5         | 14          |
| 4     | Pattern-keeper | 5         | 13          |
| 5     | Master         | 6         | 16          |
| 6     | Grand Loom     | 6         | 15          |

Crossings are named by strand pair (`A/B`, `A/C`, `B/C`, `A/D`, `B/D`,
`C/D`); a level shows only its first crossings from that list. Clearing a
level scores `100 + 10` per unused move, so a perfect campaign — every
crossing woven with the fewest possible taps — totals 970 points (one paid
hint on level 1 makes it 950). The view lists the crossing rows first (so
pointer rows line up with crossings), then a `LOOM LOOP  Level n/6  Score s`
header, a status line with the correct count (`x/L`), moves left, and a
`!! DANGER` warning at three or fewer moves left (`*** CHAMPION ***` /
`!! OUT OF MOVES` banners at the end states), a notice line, a goal line
naming the stage and the objective, the declared button row
`[Hint] [Weave] [Undo] [Retry] [Next] [Help] [Reset]`, and the controls.
The notice repeats the correct-count feedback after each weave, announces
level clears with the points banked and the next level's size and budget,
and calls out the out-of-moves and champion states with the commands that
apply there.

## Controls

Every button label lowercases to a command, and the text box / terminal
accepts exactly the same words, plus the short key aliases. Nothing is
silently ignored: an unknown command, an empty command, a tap past the
level's last crossing, an empty undo, a click off the crossing rows, or a
weave/hint attempted after the level is won or lost answers with a notice
naming the working commands and leaves the loom, moves, and score
unchanged. The only silent events are non-release pointer JSON (press/drag
host noise).

- `a`/`A`/`left`/`w`/`W`/`up` and `d`/`D`/`right`/`s`/`S`/`down` (any
  casing of the words) move the cursor across the level's crossings,
  wrapping at both ends; the notice names the selected crossing and its
  state.
- `weave` / `flip` / `enter` / `space` cycles the selected crossing from
  open (`?`) to over (`O`) to under (`U`) and back to open (`?`), costing
  one move.
- `tap:0` through `tap:5`, or the bare digits `0`–`5`, cycle a crossing
  directly (a tap past the level's last crossing is refused with a notice).
  A primary pointer release click JSON event (`type: "pointer"`,
  `event: "release"`, `button: "primary"`, `is_click: true`, `x < 28`) on
  one of the first `L` crossing rows (`y < L`) does the same.
- `hint` / `h` names the first wrong crossing and what it should be, for
  two moves from the budget; it does not change the loom. It is refused —
  at no cost — when two or fewer moves are left, so a hint can never spend
  the last move needed to act on it, and after a win or loss it explains
  the state instead.
- `u` / `undo` undoes one weave (history retains up to the last 64
  weaves); the move is not refunded, and an empty history says so.
- `retry` / `r` retries the current level with a fresh loom and move
  budget, keeping the banked score and seed. When a level is lost (out of
  moves), `enter` / `space` / `retry` / `r` retry it the same way. From
  the win screen, `retry` / `r` replays the campaign on the same seed.
- `next` / `n` is the escape hatch. During a level (or after losing one
  below level 6) the first press asks for confirmation and the second
  skips the level: no bonus, −30 points (floored at 0), fresh loom on the
  next level. Any other command in between cancels the pending skip. On
  level 6 the confirmed press gives the level up (budget spent, −30
  points, phase lost); from a lost level 6, or from the win screen,
  `next` starts the next seed's campaign, and `enter` / `space` do the
  same from the win screen.
- `help` / `?` prints the goal and every command's price, in any phase.
- `reset` restarts the whole campaign from level 1 with the same seed, at
  any time.

Text labels identify each strand pair and `OPEN`/`OVER`/`UNDER` state without
relying on color.

## Platform contract, state, and records

[`app.toml`](./app.toml) registers `loom-loop` (`name = "Loom Loop"`,
`version = "0.1.0"`, `primary_genre = "puzzle"`,
`genres = ["puzzle", "logic"]`) with `[program]` (`kind = "roc-world"`,
`source = "program/"`) and `[interfaces.web]` (`mode = "adapter"`,
`route = "/loom-loop"`). Under `[platforms]`, it declares
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`, `line_mode = true`,
`wasm_bundle = "web/loom-loop-web.wasm"`, `purity = "pure"`, and
`permissions = []`, alongside `[accessibility]` declarations
(`input_modalities = ["keypad", "pointer"]`, `timing_pressure = "none"`,
`colour_dependence = "none"`, `text_alternatives = "full"`). `wants` returns
`"{}"` ([`game/Game.roc`](./game/Game.roc) lines 504–505), matching
`purity = "pure"` and `permissions = []`.

The versioned save from `snapshot` is unchanged:
`LL2:<seed, two digits>:<level>:<score>:<moves>:<loom>`, where the loom uses
`?`, `O`, or `U` per crossing. `restore` validates the save (level 1-6, loom
length matching the level, moves within budget, score at most 2000) and
derives the phase: won only for a solved level 6, lost when the budget is
spent on an unsolved loom, otherwise in progress; a solved non-final loom is
non-canonical because play would already have advanced. Restored games start
with `cursor = 0` and empty undo history, and anything malformed or
non-canonical resets to the initial state (`init(0)`). Legacy `LL1:<three
crossing marks>` saves still restore as a level-1 game on seed 0, except a
solved legacy loom, which advances to a fresh level 2 with 160 points (as if
cleared in four moves).

The new mechanics are priced into fields the LL2 save already carries, so
no save-format change was needed and restoring cannot refund them: a hint's
two moves are in the saved move count, a skip's −30 is in the saved score
(and giving up level 6 spends the budget, so the lost phase re-derives),
and the next campaign's seed is the saved seed. What a save does not carry
is the cursor, the undo history, the notice text, and a half-pressed
`next` confirmation — restoring always cancels a pending skip, which is
the safe direction. Restored win/loss notices are re-derived from the
saved level, loom, and score, so they match live play.

`records` emits JSON with `app_id`, `save_version` (`2`), `level`, `score`,
`moves`, `loom`, `solved` (true only once the campaign is won), and
`app_result` (`app_id: "loom-loop"`, `result_kind: "puzzle"`, `players: []`,
`outcome: "in_progress" | "lost" | "won"`, `score`, `summary`).

## Host ABI & Platform Contracts

- **Shared Roc core ([`game/Game.roc`](./game/Game.roc))**: Defines
  `State : Model` (line 30) and exports
  `program = { init, update, view, layout, records, wants, snapshot, restore }`
  (lines 31–41), with `wants = |_model| "{}"` (lines 504–505) and 42 inline
  `expect` tests (lines 738–855).
- **World host adapter ([`program/main.roc`](./program/main.roc))**: Binds
  `program = Game.program` against
  [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc)
  under [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md).
  [`program/build.sh`](./program/build.sh) is a zero-argument standalone
  `wasm32` build (`--wasm-memory=8454144`, `wasm-opt -Os --all-features`,
  `wasm-tools strip` and `validate`) emitting `program/loom-loop.wasm`.
- **Web WASM adapter ([`web/main.roc`](./web/main.roc))**: Binds
  `program = Game.program` against
  [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc)
  under [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md).
  [`web/build.sh`](./web/build.sh) is a zero-argument standalone `wasm32`
  pipeline (`wasm-opt`, `wasm-tools`, plus `wasm_size_budget loom-loop loom-loop-web.wasm`
  via [`../../examples/wasm-size-budget.sh`](../../examples/wasm-size-budget.sh))
  emitting `web/loom-loop-web.wasm`.
- **Stdio line-protocol adapter ([`stdio/main.roc`](./stdio/main.roc))**:
  Exposes a custom `program = { init, update, view }` adapter (line 10)
  against
  [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc),
  driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig)
  (see [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)),
  handling `state`, `records`, and `quit`/`exit` directly while forwarding
  other lines to `(Game.program.update)(model.game, 1, line)`.
  [`stdio/build.sh`](./stdio/build.sh) is a zero-argument standalone `x64musl`
  native build emitting `stdio/loom-loop-stdio`.
- **Capabilities & wants ([`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))**:
  `wants` (`game/Game.roc:504-505`, verified by `expect wants(init(0)) == "{}"`
  at `game/Game.roc:780`; 42 inline `expect` checks total) returns `"{}"` with
  no capability requests, matching `purity = "pure"` and `permissions = []` in
  [`app.toml`](./app.toml) lines 22–23.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/loom-loop/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/loom-loop/stdio/build.sh
```

The campaign's golden paths — a perfect 970-point run, a 950-point win
with one paid hint played to completion and on into the mirrored seed-1
campaign, losing level 1 and the final level to completion (retry, skip,
give-up, and next-campaign exits), hint pricing and refusal, the two-press
skip, invalid-input feedback, snapshot/restore round-trips (including
after a hint, a skip, and a give-up), and the legacy save migration — are
the Roc expect suite in `game/Game.roc` (42 inline `expect` tests). The
build scripts emit `program/loom-loop.wasm`, `web/loom-loop-web.wasm`, and
`stdio/loom-loop-stdio`.
