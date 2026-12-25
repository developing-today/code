# Kuromasu

A deterministic 7 by 7 Kuromasu puzzle for Plaza on `roc-world`,
`roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`,
`roc-telnet`, and `roc-ssh`. Shade cells so that every
number sees exactly that many white cells along its row and column, counting
itself, no two shaded cells touch side by side, and all the white cells form
one orthogonally connected piece. A shaded cell blocks the view.

## Controls

Commands are ASCII case-insensitive and capped at 200 UTF-8 bytes (inputs over
200 bytes are ignored as invalid):

- `shade b3` shades row B, column 3, `keep b3` marks it as white and
  `clear b3` takes the mark off.
- `b3` alone, or a primary pointer release click
  (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":...,"y":...}`
  with `x >= 3`, `y >= 1`, `(x - 3) / 3 < 7`, `y - 1 < 7`) on the cell in the
  text view, cycles it from unknown to shaded to kept and back.
- `hint` shades the first cell, in reading order, that should be shaded but
  is not; if none is missing, it clears the first wrongly shaded cell. Only
  that one cell of the hidden shading is revealed, and the message names the
  cell and action (for example `Hint: shade A5.`). A hint counts as a move
  and `undo` takes its mark back, but the hint charge is never refunded.
  Hints are refused once the puzzle is solved.
- `undo` takes back the last mark change.
- `new` deals the next puzzle from the current one; `next` does the same but
  only after the puzzle is solved (before that it is a no-op); `reset`
  returns to the seed's first puzzle.
- The view carries a `[Hint] [Undo] [Next] [Reset]` button row under the
  message.

Numbered cells are always white, so marks on them are refused. In the text
view each cell takes three characters: a number, with `!` in front when it
already sees fewer cells than its count; `##` for a shaded cell, with `!` in
front when it touches another shaded cell; `o` for a kept cell; and `.` for an
unknown one. Unknown and kept cells both count as white for the win, so keep
marks are only notes. The status line counts shaded cells, numbers that do not
yet see their count, touching pairs of shaded cells, white pieces, moves,
score and hints. The score is derived from the public grid only, never the
hidden shading: 50 per shaded cell, −50 per touching pair, −25 per number
off its count, −150 per hint spent, and +500 for solving, so an untouched
puzzle can start below zero. Solving is graded by hints spent — S for none,
A for 1–2, B for 3–5, C for 6 or more — and the win message and status line
show the grade and final score. Once the puzzle is solved, further marks,
hints and undos are refused until `next` or `new` deals another puzzle.
`stdio/main.roc` exposes `Game.stdio_program` directly.

## Generation

Each puzzle number seeds a xorshift generator. It picks up to 80 cells at
random and shades each one that touches no shaded cell and leaves the white
cells in one piece, stopping at a target of 9 to 13 shaded cells. Six white
cells, in a shuffled order, then show how many cells they see.

A search fills the grid in reading order, trying white before shaded, and
prunes any shaded cell beside another, any shading that cuts the open cells
apart and any number that can no longer reach its count. While it finds a
second answer, the generator numbers one cell that rules that answer out: the
first white cell the other answer shades, or else the first white cell that
sees a different count there. When the search passes its budget of 1000
visited cells, the next unnumbered white cell in the shuffled order gets its
number instead. The loop ends once the search proves the hidden shading is the
only answer, so every deal has exactly one. The win check follows the rules
rather than the hidden shading.

## State, Wants, Records, and Snapshots

- **`wants`**: Returns `{"v":1,"subscribe":[],"requests":[]}` (pure; no host
  clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"kuromasu"`), `seed`, `puzzle`
  (string), `clues` (comma-separated string of 49 numbers, `0` for blank),
  `cells` (49-character `#`/`o`/`.` string), `shaded`, `clues_off`,
  `touching`, `white_parts`, `moves`, `score` (signed; see the formula
  above), `hints`, `grade` (`"S"`/`"A"`/`"B"`/`"C"` once won, `"-"` before),
  `won`, `message`, `board`, `hash`
  (string), `history_length`, and `app_result` (`app_id: "kuromasu"`,
  `result_kind: "puzzle"`, `players: ["player"]`,
  `outcome` in `"won" | "in_progress"`, `summary`). The hidden shading never
  appears in the records or the view.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "history": [<canonical commands>], "hash": "<u64>"}`.
  Canonical commands include `hint` and `next`; replaying a `hint` against
  the regenerated puzzle reproduces the same cell, charge and mark, and a
  `next` only replays after a solve, exactly as it was accepted.
  `restore` validates all four required keys and `version == 1`, replays
  `history` (requiring every step to change state), verifies
  `rebuilt.history == history` and the replay `hash`, and falls back to
  `init(0)` on any parse, validation, replay, or hash failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `kuromasu` (`version = "0.1.0"`,
  `[program] kind = "roc-world"`, `source = "program/"`,
  `[interfaces.web] mode = "adapter"`, `route = "/kuromasu"`,
  `wasm_bundle = "web/kuromasu-web.wasm"`).
- **Platforms**: `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
  (`default_surface = "text"`, `line_mode = true`).
- **Purity & Permissions**: `purity = "pure"`, `permissions = []`.

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/kuromasu/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/program/build.sh
node pkgs/id/apps/kuromasu/test-web.mjs
```

- `roc test pkgs/id/apps/kuromasu/game/main.roc` runs the 22 inline `expect`
  tests in `game/Game.roc`.
- `program/build.sh` outputs `program/kuromasu.wasm` and `web/build.sh`
  outputs `web/kuromasu-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/kuromasu-stdio` (`--target=x64musl`).
- `test-web.mjs` plays random marking sessions on five seeds, shades the hidden
  cells to win, checks that 40 more seeded puzzles each have exactly one answer
  and solve, deals new puzzles and tries illegal input, comparing the browser
  build with an independent JavaScript port after every command.
