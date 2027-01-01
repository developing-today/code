# Mahjong Solitaire

A deterministic single-player tile-matching puzzle on the 144-tile Turtle
layout for `roc-world`, `roc-web-wasm`, line-oriented `roc-stdio`, `roc-html`,
`roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26152).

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
the same way, so the rest can be cleared again. Shuffles are capped per deal
(3 at level 1, 2 at level 2, 1 from level 3) and cost 50, then 100, and so
on. When no arrangement can clear the remaining tiles (for example two
tiles left stacked), or no shuffles are left, the game is lost; `resign`
loses it on purpose. `undo` takes back the last removal or shuffle for 25.

Clearing a deal and typing `next` banks the deal score and raises the
level, which also shrinks the hint cap (6 at level 1 down to 2 from level
5). `next` after a loss deals again at the same level with nothing banked.
Pairs pay 100 and clearing pays 500 plus 100 per level above the first
(capped); hints cost 150, 250, and so on and select one tile of a free pair
without naming its partner. `reset` re-deals the same seed at the same
level for 200, and `new <seed>` after play has started keeps the level and
banked score for 200, so neither wipes the campaign. Costs are never
refunded by undo. The view shows GOAL and DANGER lines, the live score and
a projected grade (S for a deal with no hints, shuffles or undos).

## Controls

Position ids are 1 to 144, in layer, row and column order.

| Surface     | Action                                                                                                                                                          |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| stdio, text | `match <id> <id>` removes a free matching pair                                                                                                                  |
| stdio, text | `select <id>`; selecting a matching free tile removes the pair, the same tile deselects                                                                         |
| stdio, text | `deselect`, `hint`, `undo`, `shuffle` (only when no free pair matches), `resign`, `next` (after a win or loss), `reset`, `new <seed>`, `help`                   |
| web, world  | Primary click selects the topmost tile under the pointer; secondary click deselects. `x` is the half-tile column (0 to 29) and `y` the half-tile row (0 to 15). |

The text view draws the layout from above in half-tile cells: a tile's
top-left cell shows its face (`??` when covered), the next cell its layer
and `*` when it is free (`<` when selected). Under the map it lists every
free tile as `id:face`. Faces are `p1`-`p9` dots, `s1`-`s9` bamboo, `m1`-`m9`
characters, `We` `Ws` `Ww` `Wn` winds, `Dr` `Dg` `Dw` dragons, `F1`-`F4`
flowers and `S1`-`S4` seasons.

Commands are canonicalised: case, surrounding brackets or punctuation,
extra spaces, leading zeroes and aliases (`h`, `u`, `sh`, `d`, `r`, `n`,
`sel`, `m`) are accepted, and the view ends with a state-aware
`Buttons: [hint] [resign] [help]` row whose labels work typed exactly,
brackets included, on the default-controls deck, in the text box and in
the Quake terminal alike. Only buttons that do something right now are
listed. Illegal moves (a removed, blocked or unknown tile, a pair that
does not match, a shuffle while a pair is open, an undo with nothing to
undo, malformed input, or any move after the game ends) change nothing
but the `Notice:` line, which explains the rejection.

## State

`snapshot` encodes a JSON `version: 1` object with `version`, `seed`,
`history`, `left`, `selected`, `shuffles`, `won`, `lost`, and the additive
campaign fields `level`, `banked`, `resets`, and `reseeds`; it stores no
faces. `restore` validates `version == 1` and numeric `seed`, bounds the
campaign fields (level 1 to 99, banked no more than earlier levels could
have paid, capped resets/reseeds and history, canonical history entries
only), re-deals and replays `history`, and checks `left`, `selected`,
`shuffles`, `won`, and `lost` against the replayed state; otherwise it
falls back to `init(0)`. Legacy snapshots without the campaign fields
restore as level 1 with nothing banked. `snapshot` (`game/Game.roc:973-974`) wraps `snapshot_body(model)` with `HistorySave.with_note(..., "notice", model.notice)` so the current notice (including rejection notices) is persisted, and `restore` (`L976-977`) preserves it via `HistorySave.keep_note(...)`.

`records : Model -> Str` ([`game/Game.roc`](game/Game.roc) `L860-909`) emits 23 top-level JSON keys:

| Group               | Exact JSON Keys & Types (`game/Game.roc:860-909`)                                                                                                                                                                                                                                                |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Deal & layout state | `app_id` (`"mahjong-solitaire"`), `seed` (number), `tiles` (`{ id, x, y, z, face, free }[]`, with `face: "??"` while covered), `left` (number), `selected` (number, `0` when none), `has_pair` (boolean), `can_undo` (boolean)                                                                   |
| Campaign & counters | `shuffles` (number), `score` (number), `level` (number), `banked` (number), `grade` (string), `hints` (number), `hints_left` (number), `shuffles_left` (number), `undos` (number), `resets` (number), `reseeds` (number), `notice` (string), `moves` (number), `won` (boolean), `lost` (boolean) |
| `app_result` object | `app_id` (`"mahjong-solitaire"`), `result_kind` (`"completion"`), `players` (`["player"]`), `outcome` (`"won"                                                                                                                                                                                    | "lost" | "in_progress"`), `summary` (`"<left> tiles left after <moves> moves, <shuffles> shuffles"`) |

## Manifest and capabilities

In `app.toml`, `mahjong-solitaire` declares `name = "Mahjong Solitaire"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/mahjong-solitaire"`),
`supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface =
"text"`, `line_mode = true`, `wasm_bundle = "web/mahjong-solitaire-web.wasm"`,
`purity = "pure"`, and `permissions = []`. `game/Game.roc:855-856` implements `wants = |_model| "{}"`.

## Build and test

From the repository root (remote CI is the supported verification path;
`game/Game.roc` contains 22 `expect` checks):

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

## Host ABI & Platform Contracts

- **Core entrypoint & purity:** [`game/Game.roc`](game/Game.roc) exports `Game.program` (`game/Game.roc:70`) and `Game.stdio_program` (`game/Game.roc:76`) with `wants = |_model| "{}"` (`game/Game.roc:855-856`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`).
- **Host adapters:** [`program/main.roc`](program/main.roc) binds `Game.program` to [`roc-world/platform.roc`](../../examples/roc-world/platform.roc) ([`roc-world/ABI.md`](../../examples/roc-world/ABI.md)); [`web/main.roc`](web/main.roc) binds `Game.program` to [`roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) ([`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), bundle `web/mahjong-solitaire-web.wasm`); [`stdio/main.roc`](stdio/main.roc) binds `Game.stdio_program` to [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and [`stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) ([`roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Web & text-protocol routing:** `[interfaces.web]` declares `mode = "adapter"` at `route = "/mahjong-solitaire"`, and the remaining declared adapters (`roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`) share the same deterministic `text` surface (`line_mode = true`).

### Manifest (`app.toml`) Audit

Line-by-line parity check against `pkgs/id/apps/mahjong-solitaire/app.toml`, `game/Game.roc` (1,225 lines, 22 inline `expect` checks at `L1011-1221`), and platform build scripts (`base_sha` `64b3b218a72b36d1a400b927aca289359f1d7169`, 0 code-level drift):

| Manifest field (`app.toml`)                 | Declared value                                                                                            | Verified source / artifact                                                                                |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `[app] id`                                  | `"mahjong-solitaire"`                                                                                     | `game/Game.roc:874,899` (`app_id = "mahjong-solitaire"` in `records`)                                     |
| `[app] name` / `version`                    | `"Mahjong Solitaire"` / `"0.1.0"`                                                                         | `README.md` title & manifest metadata                                                                     |
| `[app] primary_genre` / `genres`            | `"card"` / `["card", "tabletop"]`                                                                         | 144-tile Turtle Mahjong Solitaire                                                                         |
| `[program] kind` / `source`                 | `"roc-world"` / `"program/"`                                                                              | `program/main.roc:8` (`Game.program`, `game/Game.roc:70`) & `program/build.sh` (`mahjong-solitaire.wasm`) |
| `[interfaces.web] mode` / `route`           | `"adapter"` / `"/mahjong-solitaire"`                                                                      | `web/main.roc:8` (`Game.program`), `web/build.sh`, & `test-web.mjs`                                       |
| `[platforms] supported`                     | `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` | `program/main.roc`, `web/main.roc`, `stdio/main.roc:8` (`Game.stdio_program`, `game/Game.roc:76`)         |
| `[platforms] default_surface` / `line_mode` | `"text"` / `true`                                                                                         | `game/Game.roc:852-853` (`layout`) & `stdio/build.sh` (`mahjong-solitaire-stdio`)                         |
| `[platforms] wasm_bundle`                   | `"web/mahjong-solitaire-web.wasm"`                                                                        | `web/build.sh` emits `mahjong-solitaire-web.wasm`                                                         |
| `[platforms] purity` / `permissions`        | `"pure"` / `[]`                                                                                           | `game/Game.roc:855-856` (`wants = \|_model\| "{}"`)                                                       |
