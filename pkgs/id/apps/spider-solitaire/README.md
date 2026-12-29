# Spider Solitaire (spider-solitaire)

Two-deck Spider solitaire for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26273).

The app is pure: it reads no clock and no random source. Each game's 104 cards are shuffled from its seed, so the same seed and commands give the same game on every platform.

## Rules

1. A one-suit game uses eight sets of spades, a two-suit game four sets each of hearts and spades, and a four-suit game two full decks.
2. 54 cards go to ten piles: six in each of the first four and five in the rest. Only the top card of each pile is face up. The other 50 wait in the stock.
3. Any card can go on a card one rank higher, whatever its suit. Any card or run can go on an empty pile.
4. Only a run of one suit, in order, moves as a group.
5. A full run of one suit, king down to ace, comes off the table. When a move leaves a face-down card on top, it turns face up.
6. `deal` puts one card from the stock face up on every pile. Every pile must hold a card first.
7. The game is won when all eight runs are off the table. `concede` loses it. A board with no useful move and no deal is declared stuck in the view and after the move or deal that strands it; undo, concede, restart or start a new game from there. Shuffling a whole face-up pile onto an empty pile is legal but never counts as a useful move.

The score starts at 500, loses 1 for every move or deal, and gains 100 for every finished run. The live grade follows the score less any debt: S at 900, A at 750, B at 600, C at 450, D at 300, otherwise F, and a loss is always F. A cost the score cannot pay becomes debt, settled out of the next game's starting score, so nothing is free at score 0. The view carries `GOAL:` and `DANGER:` lines (stuck board, an empty pile blocking `deal`, an empty stock, debt, cards still face down, hints and undos left) and the session win-loss record.

A refused command changes nothing, consumes nothing, and says why, for example `ERROR: not_a_run 2 cards from pile 5` or `ERROR: fill_empty_piles_first`. Input is canonicalised first: case is folded, extra whitespace collapses, and `m`, `d`, `u`, `resign` and `?` are aliases. Extra words are refused, as in `ERROR: extra_words deal takes no arguments`.

## Commands

| Command                    | Effect                                                               |
| -------------------------- | -------------------------------------------------------------------- |
| `move <from> <to> [count]` | Move cards between piles 1 to 10; `m` is short for `move`            |
| `deal`                     | Deal one card from the stock onto every pile (`d`)                   |
| `hint`                     | Name a useful move, or say to deal or concede; 10 points, 5 per game |
| `undo`                     | Take back the last move or deal; 5 points, 3 per game (`u`)          |
| `concede`                  | Lose the game (`resign`)                                             |
| `next`                     | After a win or a loss: the next seed, suits escalated or eased       |
| `new [seed] [suits]`       | Start a new game with 1, 2 or 4 suits, or the next seed              |
| `restart`                  | Deal the same seed and suits again                                   |
| `help`, `quit`             | Show the commands, or end the session                                |

With no count, a move onto a card carries the part of the run that fits it, and a move onto an empty pile carries the whole run. Give a count, as in `move 2 5 4`, to move part of a run onto an empty pile.

Games start with one suit; `new 42 2` starts seed 42 with two suits, and the seed changes the deal. `new` with no suits keeps the current suits.

The view ends with a state-aware `Buttons:` row whose labels are exactly the argument-free commands that work in that state, word for word, for the default-controls deck, the text box and the Quake terminal: for example `Buttons: deal | hint | concede | restart | new | help | quit` at the start, with `undo` appearing once there is a move to take back and `next` replacing the play commands once the game is over.

Hints and undos are capped and costly. A hint that reports no useful move costs the same as one that names a move, and only face-up cards inform it. Undo never refunds: the score after an undo is at most the score before it, less the undo cost, so a hint bought after the move stays paid. A finished game cannot be undone, hinted or played on.

`next` after a win escalates the suits (1 to 2 to 4) and after a loss eases them (4 to 2 to 1), always advancing the seed. No reset wipes the session: the win-loss record and any debt carry into every new game, and leaving a started game by `new` or `restart` counts as a loss. Restarting, or re-dealing the identical seed and suits with `new`, keeps the spent hint and undo budgets; only a genuinely different deal refills them.

## Hidden cards

Face-down cards and the stock are hidden. The view and the records show each face-down card as `##` and the stock as a count of deals left, and they never carry the seed. A snapshot holds the whole table so a restore can carry on. A restore refuses a snapshot whose cards, counting the finished runs, are not exactly the 104 cards of its game; it also bounds the counters, refuses a score the finished runs could not have earned, an over flag the table contradicts, and an undo snapshot that is not itself a valid earlier table of the same game. Snapshot fields added since the first format are additive, so older snapshots still restore, with debt, undos and the record at zero and the over flag derived from the finished runs.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/spider-solitaire/core/main.roc
bash apps/spider-solitaire/program/build.sh
bash apps/spider-solitaire/web/build.sh
bash apps/spider-solitaire/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/spider-solitaire/app.toml` (`id = "spider-solitaire"`, `name = "Spider Solitaire"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"`, `source = "program/"`, `[interfaces.web]` `mode = "adapter"`, `route = "/spider-solitaire"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/spider-solitaire-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc:121-122` `wants = |_model| "{}"`, per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md))
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (19 `expect` checks via `roc test pkgs/id/apps/spider-solitaire/core/main.roc`), covering a win and a loss played to completion, hint and undo caps and costs, canonical and refused input, the Buttons row, and legacy and forged snapshot restores.

## Host ABI & Platform Contract

This app binds to the three canonical Roc host platforms via thin entrypoints:

- **Native world host (`program/main.roc` -> `App.program`):** targets [`../../examples/roc-world/platform.roc`](../../examples/roc-world/platform.roc) and conforms to [`../../examples/roc-world/ABI.md`](../../examples/roc-world/ABI.md) (`roc-world`, plus adapter-backed `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`).
- **Browser WASM host (`web/main.roc` -> `App.program`):** targets [`../../examples/roc-web-wasm/platform.roc`](../../examples/roc-web-wasm/platform.roc) and conforms to [`../../examples/roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), emitting `web/spider-solitaire-web.wasm` for route `/spider-solitaire` (`[interfaces.web] mode = "adapter"`).
- **Stdio host (`stdio/main.roc` -> `App.stdio_program`):** targets [`../../examples/roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) and the line-oriented Zig host protocol in [`../../examples/roc-stdio/host/src/stdio_host.zig`](../../examples/roc-stdio/host/src/stdio_host.zig) (documented in [`../../examples/roc-stdio/README.md`](../../examples/roc-stdio/README.md)).
- **Capabilities & `wants`:** `core/App.roc` (lines 121–122) returns `wants = |_model| "{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md), matching [`app.toml`](app.toml) (`purity = "pure"`, `permissions = []`, `default_surface = "semantic"`, `line_mode = true`).
