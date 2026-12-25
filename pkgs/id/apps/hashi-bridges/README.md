# Hashi Bridges

A deterministic 7 by 7 Hashiwokakero puzzle for Plaza on `roc-world`,
`roc-web-wasm`, and line-oriented `roc-stdio`. Join the numbered islands with
bridges that run straight along a row or column to the next island. A pair of
islands takes at most two bridges, bridges never cross, each island ends with
exactly its number of bridges, and every island must link up into one network.

## Controls

- `a1` picks island A1. With nothing selected it selects the island; with
  another island selected it cycles the bridge between them through one, two
  and none; picking the selected island or open water clears the selection,
  and picking an island the selected one cannot reach selects it instead.
- A click on a cell in the text view is the same as picking it.
- `a1 a5` cycles the bridge between two neighbouring islands, `bridge a1 a5 2`
  sets it to 0, 1 or 2 bridges, and `clear a1 a5` removes it. Aliases:
  `toggle a1 a5`, `link a1 a5 2` / `set a1 a5 2`, `remove a1 a5` /
  `unlink a1 a5`, and `pick a1` / `choose a1` for `select a1`.
- `select a1` and `deselect` (or `esc` / `escape` / `cancel`) set or clear
  the selection.
- Arrow words (`right`, `down`, `left`, `up`, also `arrowright` …, compass
  words, WASD and `→ ↓ ← ↑`) cycle the bridge from the selected island
  toward its neighbour that way; with nothing selected they select the
  first island.
- `hint` (or `h` / `?`) makes one correct move for you: it sets the first
  bridge slot that differs from the hidden network to the network's count —
  adding, changing or removing bridges as needed — and names the move. It
  costs 150 points, and undoing the hinted bridge does not refund it.
  Repeating `hint` always solves the puzzle.
- `undo` (or `u`) takes back the last bridge change.
- `next` (or `n` / `continue`) deals puzzle number + 1, the natural move
  after solving; `new` deals the next puzzle from the current one by the
  generator step; `reset` (or `r` / `restart`) returns to the seed's first
  puzzle. The view footer shows `[Hint] [Undo] [Next] [Reset]` buttons;
  typing a bracketed label works too.

In the text view each cell takes three characters. An island shows `[n]` when
selected, `(n)` when it has exactly its number of bridges, `!n!` when it has
too many, and the bare number otherwise. A cell under a horizontal bridge shows `---`
for one and `===` for two; under a vertical bridge it shows `|` for one and
`H` for two; open water is `.`. A bridge that would cross another is refused.
The status line counts islands that have their number, bridges, separate
pieces of the network and moves, followed by the live score and hint count.
Islands over their number, and a board where every number is met but the
islands still form separate pieces, draw a `Warning:` line in the view and
in the move message. Once the puzzle is solved, further changes are refused
until `next` or `new` deals another puzzle.

## Scoring

The live score starts from a 1000 purse: +100 for each island that has
exactly its number of bridges, +500 for solving, −5 per bridge change,
−150 per hint and −50 per island currently over its number, floored at 0.
Undo takes back a bridge but refunds neither the move nor a hint.

## Generation

Each puzzle number seeds a xorshift generator. It places one island, then
makes up to 200 tries to reach a target of 8 to 12 islands: each try picks an
existing island, a direction and a distance of two to five cells, and when
every cell on the way is open water clear of bridges, puts a new island at the
end joined by one or two bridges. It then visits every island's right and
lower neighbours and, one time in three, adds one or two bridges where none is
and nothing would cross. Each island's number is its count of bridges in that
network, which always links up. The win check follows the rules rather than
the hidden network, so any valid set of bridges wins.

## State and records

`records()` reports the puzzle number, the 49 island numbers (0 for water),
the player's bridges as two strings of counts read rightward and downward from
each island, the selected island, the island, met-island, bridge and piece
counts, the move count, the live score, the hint count, whether it is won,
the board and a hash. The hidden network never appears in the records or
the view.

A snapshot holds the seed, every accepted command in a canonical form
(`select A1`, `deselect`, `bridge A1 A5 2`, `hint`, `undo`, `next` or `new`)
and the hash. Aliases and arrow moves are recorded as the canonical command
they performed, and a hint replays deterministically to the same move, so
restoring reproduces the bridges, score and hint count exactly. Restoring
refuses the snapshot when the replay hash does not match; snapshots taken
before hints and scoring existed still restore, since the hash is unchanged.

## Build and test

From the repository root (remote CI is the supported verification path):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/hashi-bridges/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/hashi-bridges/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hashi-bridges/stdio/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/hashi-bridges/program/build.sh
node pkgs/id/apps/hashi-bridges/test-web.mjs
```

`test-web.mjs` plays random sessions of picks, clicks and bridge commands on
five seeds, sets the hidden network to win, checks that 60 more seeded
networks match their numbers, form one piece and solve, deals new puzzles and
tries illegal input, comparing the browser build with an independent
JavaScript port after every command.

## Manifest metadata

Declared in `app.toml` (`id = "hashi-bridges"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/hashi-bridges"`):

- **Supported platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & bundle:** `default_surface = "text"`, `line_mode = true`, `wasm_bundle = "web/hashi-bridges-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`game/Game.roc` returns `{"v":1,"subscribe":[],"requests":[]}` from `wants`)
- **Tests:** 19 inline `expect` tests in `game/Game.roc` (`roc test game/main.roc`)
