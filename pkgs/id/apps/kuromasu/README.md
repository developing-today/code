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
- `undo` takes back the last mark change.
- `hint` applies one fixing mark itself (clearing a wrongly shaded cell
  first, then shading a missing one, then keeping an unknown white cell),
  counts as a move and costs 150 points, which undoing the mark does not
  refund.
- `next` (or `new`) deals the next puzzle from the current one, including
  after a win; `reset` clears the current puzzle back to a fresh board,
  keeping the seed and puzzle. The view declares a `[Hint] [Undo] [Next]
[Reset]` button row; the buttons send those same text commands.

The status line carries a live score computed from the visible board only
(never the hidden shading): 100 per satisfied number, minus 75 per touching
pair of shaded cells, 75 per extra white piece, 50 per number that already
sees too few white cells, 2 per move and 150 per hint, plus 1000 for
solving. Marks that leave a conflict name it in the message, and refused or
unrecognised commands explain themselves instead of staying silent; such
feedback changes only the message and is never recorded in the history.

Numbered cells are always white, so marks on them are refused. In the text
view each cell takes three characters: a number, with `!` in front when it
already sees fewer cells than its count; `##` for a shaded cell, with `!` in
front when it touches another shaded cell; `o` for a kept cell; and `.` for an
unknown one. Unknown and kept cells both count as white for the win, so keep
marks are only notes. The status line counts the score, shaded cells, numbers that do not
yet see their count, touching pairs of shaded cells, white pieces, hints and
moves, and the view repeats the goal and the button row under the message.
Once the puzzle is solved, further marks, hints and undos are refused until
`next` deals another puzzle. `stdio/main.roc` exposes `Game.stdio_program` directly.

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

- **`wants`**: Returns `{}` (`game/Game.roc:720`, pure; no host
  clock or capability requests).
- **`records`**: Emits JSON with `app_id` (`"kuromasu"`), `seed`, `puzzle`
  (string), `clues` (comma-separated string of 49 numbers, `0` for blank),
  `cells` (49-character `#`/`o`/`.` string), `shaded`, `clues_off`,
  `touching`, `white_parts`, `moves`, `hints`, `score`, `won`, `message`,
  `board`, `hash`
  (string), `history_length`, and `app_result` (`app_id: "kuromasu"`,
  `result_kind: "puzzle"`, `players: ["player"]`,
  `outcome` in `"won" | "in_progress"`, `summary`). The hidden shading never
  appears in the records or the view.
- **`snapshot` / `restore`**: Encodes version-1 JSON
  `{"version": 1, "seed": <u64>, "history": [<canonical commands>], "hash": "<u64>", "message": "<text>"}`.
  The message is stored because refused-command feedback changes only the
  message and is never recorded in the history, so replaying the history
  alone cannot reproduce it; every other field is rebuilt exactly by the
  replay. `restore` validates `version == 1` and a numeric `seed`, replays
  `history` (requiring every step to be accepted under its canonical form,
  so `rebuilt.history == history`), verifies the replay `hash`, and then
  restores the saved message; snapshots written before the message field
  existed restore with the replayed message. It falls back to `init(0)` on
  any parse, validation, replay, or hash failure.

## Platforms, Build, and Test

Declared in `app.toml`:

- **App ID / Route**: `kuromasu` (`name = "Kuromasu"`, `version = "0.1.0"`,
  `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`,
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

- `roc test pkgs/id/apps/kuromasu/game/main.roc` runs the 23 inline `expect`
  tests in `game/Game.roc`.
- `program/build.sh` outputs `program/kuromasu.wasm` and `web/build.sh`
  outputs `web/kuromasu-web.wasm` (`--target=wasm32 --wasm-memory=8454144`,
  `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`).
- `stdio/build.sh` outputs `stdio/kuromasu-stdio` (`--target=x64musl`).
- `test-web.mjs` plays random marking sessions on five seeds, shades the hidden
  cells to win, checks that 40 more seeded puzzles each have exactly one answer
  and solve, deals new puzzles and tries illegal input, comparing the browser
  build with an independent JavaScript port after every command.

## Manifest & Platforms

- **Manifest (`app.toml`):** `id = "kuromasu"`, `name = "Kuromasu"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`.
- **Program:** `[program]` `kind = "roc-world"`, `source = "program/"`.
- **Web interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/kuromasu"`, `wasm_bundle = "web/kuromasu-web.wasm"`.
- **Platforms:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
- **Purity & permissions:** `purity = "pure"`, `permissions = []`; verified against `game/Game.roc:720` (`wants = |_model| "{}"`).
- **Verification commands (from repo root):**
  - `nix develop ./pkgs/id --command roc test pkgs/id/apps/kuromasu/game/main.roc` (23 inline `expect` checks in `game/Game.roc`)
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/program/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/web/build.sh`
  - `nix develop ./pkgs/id --command bash pkgs/id/apps/kuromasu/stdio/build.sh`
  - `node pkgs/id/apps/kuromasu/test-web.mjs`

## Host ABI & Platform Contracts

Verified line-by-line against [`app.toml`](app.toml), [`game/Game.roc`](game/Game.roc), and the living host specifications:

- **[`program/main.roc`](program/main.roc) ([`roc-world`](../../examples/roc-world/ABI.md)):** Binds [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) with `program = Game.program` (8-field record at [`game/Game.roc`](game/Game.roc) lines 45–55: `init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`). Built by standalone `program/build.sh` (`--target=wasm32 --wasm-memory=8454144`, `wasm-opt -Os --all-features`, `wasm-tools strip`, `wasm-tools validate`) to `program/kuromasu.wasm`.
- **[`web/main.roc`](web/main.roc) ([`roc-web-wasm`](../../examples/roc-web-wasm/ABI.md)):** Binds [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) with `program = Game.program`. Built by standalone `web/build.sh` to `web/kuromasu-web.wasm`, matching [`app.toml`](app.toml) `wasm_bundle`.
- **[`stdio/main.roc`](stdio/main.roc) ([`roc-stdio`](../../examples/roc-stdio/README.md)):** Binds [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) with `program = Game.stdio_program` ([`game/Game.roc`](game/Game.roc) lines 56–61), driven by [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig). Built by standalone `stdio/build.sh` (`--target=x64musl`) to `stdio/kuromasu-stdio`.
- **Wants & capabilities:** [`game/Game.roc`](game/Game.roc) lines 719–720 implement `wants = |_model| "{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), [`roc-world/ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol), and [`roc-web-wasm/ABI.md#capability-protocol`](../../examples/roc-web-wasm/ABI.md#capability-protocol), matching `purity = "pure"` and `permissions = []` in [`app.toml`](app.toml) (`app.toml:22-23`).
- **Text-surface adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`):** Hosted through the shared `roc-world` program with `default_surface = "text"` and `line_mode = true`, backed by 23 inline `expect` tests in [`game/Game.roc`](game/Game.roc).

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the `kuromasu` Roc Plaza puzzle app (`pkgs/id/apps/kuromasu`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily)
