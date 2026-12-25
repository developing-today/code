# Peg Solitaire (peg-solitaire)

Peg Solitaire on the 33-hole English cross board, on `roc-world`, `roc-web-wasm` and `roc-stdio`.

The game is pure: it reads no clock and no random source, so the same seed and the same moves give the same game on every surface.

## Rules

- The board is a 7x7 square with its four 2x2 corners cut away, leaving 33 holes. All holes but one start with a peg.
- A peg jumps up, down, left or right over a neighbouring peg into the empty hole just beyond it. The jumped peg is removed.
- The game ends when no jump is left. One peg left in the centre is a perfect finish.

| Pegs left at the end | Finish                  |
| -------------------- | ----------------------- |
| 1, in the centre     | Perfect                 |
| 1, elsewhere         | One peg left            |
| 2 or 3               | Excellent               |
| 4 or 5               | Good                    |
| 6 or more            | The number of pegs left |

## Seeds

The seed picks the hole that starts empty. Seed 0, and every multiple of 33, is the classic centre start. Seeds 1 to 32 pick the other holes in reading order, from the top row down.

## Controls

| Surface | Control                                                               |
| ------- | --------------------------------------------------------------------- |
| Text    | `jump <row,col> <row,col>` jumps from the first hole to the second    |
| Text    | `undo`, `reset`, `next` (next seed / start hole), `new <seed>`        |
| Pointer | Button row under the board: `[Undo] [Hint] [Next] [Reset]`            |
| Pointer | Click a peg that can jump to select it, then click a highlighted hole |
| Pointer | Click the selected peg again to deselect it; a secondary click undoes |

Rows and columns are numbered from 1, so the centre is `4,4`. Pointer events expect a JSON `type: "pointer"`, `event: "release"`, `is_click: true` payload with 0-based `x` (column) and `y` (row) and `button` set to `"primary"` or `"secondary"`.

## Views and records

The text view shows pegs as `o`, empty holes as `.`, the selected peg as `@` and the holes it can jump into as `+`, with the pegs left, the jumps available and the moves made.

`records` emits JSON containing `app_id` (`"peg-solitaire"`), `seed`, `start` (`"<row>,<col>"`), `board`, `pegs`, `jumps`, `moves`, `over`, `perfect`, `tier`, `score`, `warning`, `next_seed`, and an `app_result` object (`app_id`, `result_kind: "completion"`, `players: ["player"]`, `outcome: "in_progress" | "won" | "finished"`, `summary`).

## Snapshot

`snapshot` encodes a JSON `version: 1` object with `version`, `seed`, `history`, `selected` (0-based board index, or `49` when no peg is selected), and `board` (without selection highlighting). `restore` re-deals and replays `history`, checks that `version == 1`, `seed` and `selected` are numeric, `selected` is either `49` or a peg with at least one legal jump, and `board` matches the replayed state; otherwise it falls back to `init(0)`.

## Manifest and capabilities

Declared in `app.toml` (`id = "peg-solitaire"`, `name = "Peg Solitaire"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`):

- **Program & web interface:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/peg-solitaire"` (`wasm_bundle = "web/peg-solitaire-web.wasm"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & capabilities:** `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`, `wants = |_model| "{}"` in `game/Game.roc`

## Build and test

From `pkgs/id`, inside `nix develop` (`game/Game.roc` contains 30 `expect` checks):

```sh
roc test apps/peg-solitaire/game/main.roc
bash apps/peg-solitaire/program/build.sh
bash apps/peg-solitaire/web/build.sh
bash apps/peg-solitaire/stdio/build.sh
```

The build scripts emit `program/peg-solitaire.wasm`, `web/peg-solitaire-web.wasm`, and `stdio/peg-solitaire-stdio`.

Score: 100 per peg removed plus a finish bonus (perfect 5000). `hint` selects and names the jump that leaves the most jumps open. Buttons under the board: [Undo] [Hint] [Next] [Reset]; text commands still work in the terminal/text box. The view always shows the goal (1 peg in the centre; 2-3 excellent, 4-5 good) and warns `DANGER` when only one jump is left with pegs stranded, when every jump ends the game badly, or when no moves are left (with undo/reset/next guidance). `next` deals seed + 1, moving the empty start hole on from the centre through the other holes.
