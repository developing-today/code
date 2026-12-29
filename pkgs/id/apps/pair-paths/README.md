# Pair Paths (pair-paths)

A Numberlink-style path puzzle on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`. Join each pair of matching letters with a path of orthogonal steps. Paths may not cross, and together they must fill every cell of the grid.

The game is pure: it reads no clock and no random source. The deal comes from the seed alone, so the same seed and the same moves give the same game on every surface.

## Rules

- The grid is 5x5 to 8x8. Each pair of capital letters (`A`, `B`, ...) is two endpoints of one colour.
- A path starts at one of its pair's endpoints and steps up, down, left or right. It may not repeat a cell, enter another pair's endpoint, or run on past its own other endpoint.
- Drawing a path over another colour's path cuts that path back to just before the crossing.
- The puzzle is solved when every pair is joined and every cell is covered.
- There is a move budget — three recorded moves per cell (75 on 5x5, 192 on 8x8), tightening by one row of moves per level past 4, never below one move per cell plus one per pair. Spending the budget without solving loses the game (grade F); solving on the last budget move still wins. The view's `GOAL:` and `DANGER:` lines state the goal, the budget and how much of it is left.

## Deals

A deal starts from a path that snakes through every cell, shuffles it with backbite moves (join an end of the path to a neighbouring cell and reverse the loop that makes), then cuts it into segments of three or more cells. Each segment's two ends become a pair, so every deal has at least one full solution. The seed picks the size (5 to 8) unless `new <seed> <size>` names one.

## Controls

| Surface | Control                                                                                                                                                                                                    |
| ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Text    | `draw <letter> <row,col> ...` replaces that letter's path, starting at one of its endpoints (aliases: `path`, `route`, `line`; the colour may also be its number, `draw 1 ...`)                            |
| Text    | `clear <letter>` (aliases: `erase`, `remove`), `reset` (alias: `restart`), `new <seed> [5\|6\|7\|8]`, `help`                                                                                               |
| Text    | `up`/`down`/`left`/`right` extend the active path one step from its tip; also `north`/`south`/`east`/`west`, `arrowup` etc., `↑↓←→`, `w`/`a`/`s`/`d`, `n`/`e`, and `extend`/`step`/`go`/`move <direction>` |
| Text    | `hint` (alias: `?`), `undo` (alias: `back`), `next` (alias: `continue`, after a win or a loss)                                                                                                             |
| Pointer | Tap an endpoint to start its path, tap next to the tip to extend it, tap a path cell to cut back to it, tap the far endpoint to finish                                                                     |
| Pointer | A secondary tap clears the path under it                                                                                                                                                                   |

Rows and columns are numbered from 1, so `draw a 1,1 1,2 2,2` runs from the top-left corner. Commands are case-insensitive and tabs count as spaces; the text box and the Quake-style terminal take exactly the same commands. The view footer carries a state-aware `Buttons:` row — for example `Buttons: [Hint] [Help]` on a fresh board, `Buttons: [Hint] [Undo] [Reset] [Help]` mid-game, `Buttons: [Next] [Undo] [Reset] [Help]` after a win — listing only labels that work right now, and each label works typed exactly as shown. Aliases and direction words are canonicalised to `draw`/`clear` (with the colour as a letter) before they are recorded, so the move history only ever holds canonical moves.

A command that changes nothing — an illegal path, a bad argument, a dead control such as `next` before the game ends or `undo` with nothing recorded, an unknown word, a tap that does nothing — spends no move and sets a free explanatory `NOTICE:` line naming the problem and the fix, instead of failing silently. (A pointer press that is not a click yet is half a tap and sets no notice.)

## Score, grade, hints, undo, next

The live score is 10 points per filled cell, 150 per joined pair and 500 for solving, minus 50 per hint and 25 per undo, floored at zero. A win grades S/A/B/C by score against the puzzle maximum (every cell, every pair, the win bonus, nothing spent); a loss grades F. The view's grade line shows the running score against that maximum.

`hint` shows the next step of the first unfinished colour as a copyable `draw` command (a path that has wandered off its route is restarted from its endpoint); it is charged once while showing and clears on the next move. Hints are capped at 5 per puzzle (3 from level 6), so following hints alone cannot play a game to completion. `undo` drops the last recorded move and replays the rest — it works after a win, and can rescue a loss by freeing budget — and is likewise capped at 5 (3 from level 6) at 25 points each. Both counters survive `reset`: resetting restarts the same seed, size and level with paths and history cleared, but spent hints and undos stay spent, so hinting the solution and resetting cannot launder the penalty or refill the caps. Asking `new` for the seed and size already on the board is treated as such a reset for the same reason; a genuinely new seed or size deals a fresh puzzle at level 1.

After a win, `next` deals the next seed on a grid one size larger (up to 8x8) at the next level; once the size caps, the tightening budget and the level-6 hint/undo caps carry the escalation. After a loss, `next` deals the next seed at the same size and level.

## Views and records

The text view shows endpoints as capital letters, path cells as small letters and empty cells as dots, with `GOAL:` and `DANGER:` lines, the live score, level, joined pairs, filled cells, moves against the budget, hint and undo counts, a grade line, any `NOTICE:` from a rejected command, any hint currently showing, and the state-aware `Buttons:` row. Records carry the grid, each path, those counts, the budget and moves left, the score and its maximum, the grade, hint and undo counts, level, and whether the puzzle is won or lost (the result outcome is `won`, `lost` or `in_progress`). They never carry the routes the deal was cut from, the current hint text, or the transient notice.

## Snapshot

A snapshot encodes a JSON object (`version: 1`) holding `seed`, `size_pref` (`0` or `5`–`8`), and `history`, with `grid` and `won` as checks, plus `hints`, `hint_shown` and `level`. Those three are optional: a legacy snapshot without them restores with no hints taken, no hint showing and level 1. `undos` and `lost` are newer optional keys, written only when non-default, so a snapshot with no undos spent and no loss is byte-identical to the older format; the transient notice is never stored, so a rejected command leaves the snapshot byte-identical too. The hint text is never stored — it is a deterministic function of the replayed state, so `hint_shown` alone rebuilds it.

`restore` re-deals and replays the moves and falls back to `init(0)` if the JSON is malformed, any move fails or is not in canonical form, the history exceeds the move budget, or a check disagrees. The arcade fields are bounded: `hints` to 64 (so a legacy snapshot from before the cap still restores, though it buys no further hints), `undos` to 5, `level` to 1000, and `lost` must match the replayed budget exactly. A forged counter can only hurt its owner — hints and undos subtract score — though, as with any local save without a checksum, editing `hints` down in the file itself cannot be detected.

## Platforms and capabilities

Declared in `app.toml` (`id = "pair-paths"`, `name = "Pair Paths"`, `version = "0.1.0"`, `primary_genre = "puzzle"`, `genres = ["puzzle", "logic"]`, `[program] kind = "roc-world"`, `source = "program/"`):

- Route: `/pair-paths` (`[interfaces.web]`, `mode = "adapter"`)
- Supported platforms: `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- Surface & input: `default_surface = "text"`, `line_mode = true`
- Web WASM bundle: `web/pair-paths-web.wasm`
- Purity & permissions: `purity = "pure"`, `permissions = []` (`game/Game.roc:908` `wants = |_model| "{}"`; see [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))

## Build and test

From the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/pair-paths/game/main.roc        # 37 expect checks in game/Game.roc
nix develop ./pkgs/id --command bash pkgs/id/apps/pair-paths/program/build.sh         # builds program/pair-paths.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/pair-paths/web/build.sh             # builds web/pair-paths-web.wasm
nix develop ./pkgs/id --command bash pkgs/id/apps/pair-paths/stdio/build.sh           # builds stdio/pair-paths-stdio
node pkgs/id/apps/pair-paths/test-web.mjs
```

## Host ABI & Platform Contracts

This app implements the canonical host ABI contracts documented in
[`roc-world/ABI.md`](../../examples/roc-world/ABI.md) and
[`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md):

- **Entrypoint bindings:** `program/main.roc` wires `Game.program` for `roc-world`, `web/main.roc` wires `Game.program` for `roc-web-wasm` (`web/pair-paths-web.wasm`), and `stdio/main.roc` wires `Game.stdio_program` for `roc-stdio`.
- **Manifest contract (`app.toml`):** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`, `purity = "pure"`, `permissions = []`.
- **Capability subscription (`wants`, `game/Game.roc:908`):** defines `wants = |_model| "{}"`, requesting no host capabilities under [`../../crates/id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and matching `purity = "pure"`, `permissions = []` in `app.toml`.
