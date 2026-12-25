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
7. The game is won when all eight runs are off the table.

The score starts at 500, loses 1 for every move or deal, and gains 100 for every finished run.

A refused move changes nothing and says why, for example `ERROR: not_a_run 2 cards from pile 5` or `ERROR: fill_empty_piles_first`.

## Commands

| Command                    | Effect                                                    |
| -------------------------- | --------------------------------------------------------- |
| `move <from> <to> [count]` | Move cards between piles 1 to 10; `m` is short for `move` |
| `deal`                     | Deal one card from the stock onto every pile              |
| `new [seed] [suits]`       | Start a new game with 1, 2 or 4 suits, or the next seed   |
| `restart`                  | Deal the same game again                                  |
| `help`, `quit`             | Show the commands, or end the session                     |

With no count, a move onto a card carries the part of the run that fits it, and a move onto an empty pile carries the whole run. Give a count, as in `move 2 5 4`, to move part of a run onto an empty pile.

Games start with one suit; `new 42 2` starts seed 42 with two suits.

## Hidden cards

Face-down cards and the stock are hidden. The view and the records show each face-down card as `##` and the stock as a count of deals left, and they never carry the seed. A snapshot holds the whole table so a restore can carry on. A restore refuses a snapshot whose cards, counting the finished runs, are not exactly the 104 cards of its game.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/spider-solitaire/core/main.roc
bash apps/spider-solitaire/program/build.sh
bash apps/spider-solitaire/web/build.sh
bash apps/spider-solitaire/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/spider-solitaire/app.toml` (`id = "spider-solitaire"`, `version = "0.1.0"`, `route = "/spider-solitaire"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/spider-solitaire-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (9 `expect` checks via `roc test pkgs/id/apps/spider-solitaire/core/main.roc`)

Arcade pass: live score/grade where missing, `hint` (score cost, names or
picks a legal move), `undo` of the last move where missing, `next` after a
win, and a declared button row for the default-controls deck / text box /
Quake terminal. Keyboard/text input preserved.
