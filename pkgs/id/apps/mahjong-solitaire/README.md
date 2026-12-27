# Mahjong Solitaire

A deterministic single-player tile-matching puzzle on the 144-tile Turtle
layout for `roc-world`, `roc-web-wasm` and line-oriented `roc-stdio`
(#26152).

## Rules

The Turtle stacks 144 tiles on five layers: 87 on the bottom, then 36, 16,
4 and a single tile on top. A tile is free when no tile on the layer above
overlaps it and at least one of its long sides (left or right) has no tile
beside it on its own layer. Remove free tiles in matching pairs: identical
tiles match, any flower matches any flower and any season matches any
season. Clear the layout to win.

The set has four of each dot, bamboo and character tile (1 to 9), each wind
and each dragon, plus one of each of the four flowers and four seasons.

## Deals

The seed fixes the deal. Starting from the full layout, tiles are removed
two at a time in a seeded order, each pair free at its turn, and the 72
face pairs are dealt onto those pairs in a seeded order, so every deal can
be cleared. The same seed always gives the same deal.

When no free pair matches, `shuffle` re-deals the faces still on the layout
the same way, so the rest can be cleared again. When no arrangement can
clear the remaining tiles (for example two tiles left stacked), the game is
lost. `undo` takes back the last removal or shuffle.

## Controls

Position ids are 1 to 144, in layer, row and column order.

| Surface     | Action                                                                                                                                                          |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `match <id> <id>` removes a free matching pair                                                                                                                  |
| stdio, text | `select <id>`; selecting a matching free tile removes the pair, the same tile deselects                                                                         |
| stdio, text | `deselect`, `undo`, `shuffle` (only when no free pair matches), `reset`, `new <seed>`                                                                           |
| web, world  | Primary click selects the topmost tile under the pointer; secondary click deselects. `x` is the half-tile column (0 to 29) and `y` the half-tile row (0 to 15). |

The text view draws the layout from above in half-tile cells: a tile's
top-left cell shows its face (`??` when covered), the next cell its layer
and `*` when it is free (`<` when selected). Under the map it lists every
free tile as `id:face`. Faces are `p1`-`p9` dots, `s1`-`s9` bamboo, `m1`-`m9`
characters, `We` `Ws` `Ww` `Wn` winds, `Dr` `Dg` `Dw` dragons, `F1`-`F4`
flowers and `S1`-`S4` seasons.

Illegal moves (a removed, blocked or unknown tile, a pair that does not
match, a shuffle while a pair is open, an undo with nothing to undo,
malformed input, or any move after the game ends) leave the state
unchanged.

## State

`snapshot` encodes a JSON `version: 1` object with `version`, `seed`,
`history`, `left`, `selected`, `shuffles`, `won`, and `lost`; it stores no
faces. `restore` validates `version == 1` and numeric `seed`, re-deals and
replays `history`, and checks `left`, `selected`, `shuffles`, `won`, and
`lost` against the replayed state; otherwise it falls back to `init(0)`.

`records` emits JSON containing `app_id` (`"mahjong-solitaire"`), `seed`,
`tiles` (each remaining tile as `{ id, x, y, z, face, free }`, with `face`
set to `"??"` while covered), `left`, `selected` (`0` when none), `has_pair`,
`shuffles`, `can_undo`, `moves`, `won`, `lost`, and `app_result` (`app_id`,
`result_kind: "completion"`, `players: ["player"]`, `outcome: "won" | "lost"
| "in_progress"`, `summary`).

## Manifest and capabilities

In `app.toml`, `mahjong-solitaire` declares `route = "/mahjong-solitaire"`,
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface =
"text"`, `line_mode = true`, `wasm_bundle = "web/mahjong-solitaire-web.wasm"`,
`purity = "pure"`, and `permissions = []`. `wants` returns `"{}"`.

## Build and test

From the repository root (remote CI is the supported verification path;
`game/Game.roc` contains 17 `expect` checks):

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/mahjong-solitaire/game/main.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/mahjong-solitaire/program/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mahjong-solitaire/web/build.sh
nix develop ./pkgs/id --command bash pkgs/id/apps/mahjong-solitaire/stdio/build.sh
node pkgs/id/apps/mahjong-solitaire/test-web.mjs
```

The build scripts emit `program/mahjong-solitaire.wasm`,
`web/mahjong-solitaire-web.wasm`, and `stdio/mahjong-solitaire-stdio`. All
game rules live in `game/Game.roc`; the three entrypoints only expose it.

Arcade pass: live score/grade where missing, `hint` (score cost, names or
picks a legal move), `undo` of the last move where missing, `next` after a
win, and a declared button row for the default-controls deck / text box /
Quake terminal. Keyboard/text input preserved.
