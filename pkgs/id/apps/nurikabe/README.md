# Nurikabe

A deterministic 7 by 7 Nurikabe puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Paint the sea so that every
island holds exactly one number and that many cells, all the sea is one
orthogonally connected piece, and no 2 by 2 block is all sea.

## Controls

- `sea b3` paints row B, column 3 as sea, `dot b3` marks it as island and
  `clear b3` takes the mark off.
- `b3` alone, or a primary pointer click (`type: "pointer"`, `event: "release"`,
  `button: "primary"`, `is_click: true`, `x >= 4`, `y >= 1`, mapping
  `col = (x - 4) / 2` and `row = y - 1`) on the cell in the text view, cycles
  it from unknown to sea to island and back.
- `undo` takes back the last mark change. `hint` paints one true sea cell.
- The button row under the grid — `[Undo] [Hint] [New] [Reset]` — works by tap/click, no keyboard needed.
- Live score: +10 per correct sea cell, +50 per completed island, +200 for the solve; wrong sea, pools and split sea cost points. Pool and island-overfull moves are called out in the message line, and overfull islands show `!` in the Islands line.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

Inputs longer than 200 UTF-8 bytes are ignored. Numbered cells cannot be
marked. Unknown and island cells both count as land for the win, so island
marks are only notes. The `Islands` line counts, for each number, the cells
joined to it through other island marks. Once the puzzle is solved, further
marks and undos are refused until a new puzzle is dealt.

## Generation

Each puzzle number seeds a xorshift generator that grows a hidden layout on a
grid of sea. It first seeds up to six islands and grows each toward two to five
cells, then turns cells of any remaining 2 by 2 block of sea into land,
preferring cells that extend a small island. A cell only becomes land when it
does not join two islands, keeps every island at eight cells or fewer and
leaves the sea in one piece. A layout that still has a block of sea after 200
picks is dropped and grown again. Each island's size is shown at its
lowest-numbered cell. The win check follows the rules rather than the hidden
layout, so any valid painting wins.

## State and records

`records()` emits JSON containing `app_id` (`"nurikabe"`), `seed`, `puzzle`,
`clues`, `cells` (each cell as a number, `#` for sea, `*` for an island mark,
or `.` for unknown), `islands`, `sea`, `sea_parts`, `pools`, `moves`, `won`,
`message`, `board`, `hash`, `history_length`, and `app_result` (`app_id`,
`result_kind: "puzzle"`, `players: ["player"]`, `outcome: "won" |
"in_progress"`, `summary: "<sea> sea cells, <moves> moves"`). The hidden
layout never appears in the records or the view.

`snapshot` encodes a JSON `version: 1` object with `version`, `seed`,
`history` (every accepted command), and `hash`. `restore` validates all four
fields (`version == 1`, numeric `seed`, array `history`), replays `history`
from `init(seed)` requiring every step to change state and `rebuilt.history ==
history`, and verifies `hash`; on any failure it falls back to `init(0)`.

## Manifest and capabilities

In `app.toml`, `nurikabe` declares `version = "0.1.0"`, `primary_genre = "indie"`,
`genres = ["indie", "strategy"]`, `[program]` (`kind = "roc-world"`, `source = "program/"`), `route = "/nurikabe"` (`mode = "adapter"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`,
`default_surface = "text"`,
`line_mode = true`, `wasm_bundle = "web/nurikabe-web.wasm"`, `purity = "pure"`,
and `permissions = []`. `wants` returns `{"v":1,"subscribe":[],"requests":[]}`.

## Build and test

From the repository root (remote CI is the supported verification path; `game/Game.roc` contains 17 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/nurikabe/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/nurikabe/program/build.sh
node pkgs/id/apps/nurikabe/test-web.mjs
```

The build scripts emit `program/nurikabe.wasm`, `web/nurikabe-web.wasm`, and
`stdio/nurikabe-stdio`. `test-web.mjs` plays random marking sessions on five
seeds, paints the hidden sea to win, deals new puzzles and tries illegal input,
comparing the browser build with an independent JavaScript port after every
command.
