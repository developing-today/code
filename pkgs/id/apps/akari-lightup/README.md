# Akari Light Up

A deterministic 7 by 7 Akari (Light Up) puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Place bulbs on white cells so
that every white cell is lit, no bulb shines on another bulb, and every
numbered wall touches exactly that many bulbs. A bulb lights its own cell and
every cell along its row and column until a wall.

## Controls

Inputs are case-insensitive and capped at 200 UTF-8 bytes (longer inputs are
ignored). Coordinates use row letters `A`–`G` and column digits `1`–`7`:

- `bulb b3` puts a bulb in row B, column 3, `mark b3` marks it as no bulb, and
  `clear b3` empties it.
- `b3` alone toggles a bulb; a JSON primary pointer release click event
  (`{"type":"pointer","event":"release","button":"primary","is_click":true,"x":...,"y":...}`)
  on a cell in the text view (`x >= 4`, `y >= 1`) also toggles a bulb.
- `undo` takes back the last change.
- `new` deals the next puzzle from the current one; `reset` returns to the
  seed's first puzzle.

The board shows walls as their numbers, bulbs as `@` (or `!` when a bulb
shines on another), lit cells as `+`, no-bulb marks as `x` and dark cells as
`.`. Walls cannot be marked. Once the puzzle is solved, further changes and
undos are refused until a new puzzle is dealt.

## Generation

Each puzzle number seeds a xorshift generator. Every cell in the top half is a
wall with a one in four chance, mirrored through the centre. The white cells
are then visited in a shuffled order and each one that is still dark gets a
bulb, and every wall is numbered with its count of neighbouring bulbs. A small
solver counts the answers to that puzzle; when there is more than one, the
next number in the seed's chain is tried, so every dealt puzzle has exactly
one answer (after forty tries the last puzzle is kept). The puzzle number shown
is the one that was kept.

## State, records, and snapshots

`records()` emits JSON containing `app_id`, `seed`, `puzzle`, `walls`, `cells`,
`lit`, `white`, `glare`, `walls_right`, `moves`, `won`, `message`, `board`,
`hash`, `history_length`, and `app_result` (`app_id`, `result_kind: "puzzle"`,
`players: ["player"]`, `outcome: "won" | "in_progress"`, `summary`). The answer
never appears in `records()` or `view()`.

`snapshot()` emits JSON `{"version":1,"seed":<u64>,"history":[...],"hash":"<u64>"}`
holding the seed, every accepted canonical command, and the state digest.
`restore()` requires `version == 1`, replays `history` (rejecting any no-op or
divergent replay), verifies `hash`, and falls back to `init(0)` on any failure.

## Platforms and manifest

Declared in `app.toml` (`id = "akari-lightup"`, `version = "0.1.0"`, web adapter
route `/akari-lightup`):

- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/akari-lightup-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`wants` returns `{"v":1,"subscribe":[],"requests":[]}`)

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/akari-lightup/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/akari-lightup/program/build.sh
node pkgs/id/apps/akari-lightup/test-web.mjs
```

`test-web.mjs` plays random sessions on five seeds, places the hidden bulbs to
win, deals new puzzles and tries illegal input, comparing the browser build
with an independent JavaScript port, solver included, after every command.
