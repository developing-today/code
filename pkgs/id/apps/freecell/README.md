# FreeCell (freecell)

FreeCell solitaire for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (#26271).

The app is pure: it reads no clock and no random source. Deal N comes from the classic numbered-deal generator, so deal 1 starts `JD 2D 9H JC 5D 7H 7C 5H` here and in other FreeCell programs that number their deals the same way. The same commands give the same game on every platform.

## Rules

1. All 52 cards are dealt face up into eight columns: seven cards in the first four and six in the rest.
2. Four free cells each hold one card. Four home piles build each suit up from the ace to the king.
3. A column takes a card one rank lower and of the other colour. An empty column takes any card.
4. Only the top card of a column or a free cell moves, but a run in order can move as one supermove. A supermove carries up to (free cells + 1) × 2^(empty columns) cards, not counting the column it moves to.
5. The deal is won when every home pile reaches its king, and stuck when no legal move remains; both are announced at once, and `undo`, `restart` or `new` is the way out of a dead end. Reaching 13, 26 or 39 cards home is announced with the score.

A refused move changes nothing and says why, for example `ERROR: does_not_fit 5H on 6H` or `ERROR: too_many_cards 6 capacity 5`.

## Commands

| Command                    | Effect                                                 |
| -------------------------- | ------------------------------------------------------ |
| `move <from> <to> [count]` | Move cards; `m` is short for `move`                    |
| `move <from><to>`          | The same, written as one word: `move 3a`, `move 1h`    |
| `auto` (`a`)               | Send home every card that no card still out could need |
| `undo` (`u`)               | Reverse the last move (one card of an `auto` run)      |
| `hint` (`tip`)             | Name a legal move: home first, then a fitting column   |
| `score`                    | Show the score: 100/card home + 500 won − 2/move       |
| `new [deal]` (`next`)      | Start deal 1 to 1000000, or the next deal              |
| `restart`                  | Deal the same number again                             |
| `help`, `quit`             | Show the commands, or end the session                  |

Places are columns `1` to `8`, free cells `a` to `d` and home `h`. Between columns, a move with no count carries the run whose lowest card fits the column it lands on, or, onto an empty column, the longest run the supermove capacity allows. Give a count, as in `move 2 5 3`, to move a shorter run onto an empty column.

`auto` sends a card home when it fits there and both home piles of the other colour already hold the rank below it. Aces and twos always go.

## Records and saves

Records carry the deal number, the columns, the free cells, the home piles, the move count, the journal and an `app_result` whose outcome is `won` or `in_progress`.

A snapshot holds the same table. A restore refuses a snapshot that does not hold each of the 52 cards exactly once, counting the cards each home pile stands for, and starts deal 1 instead.

## Manifest metadata (`app.toml`)

- **App ID / Route:** `freecell` (`FreeCell`, `version = "0.1.0"`, `[program] kind = "roc-world"`, `source = "program/"`, web adapter route `/freecell`)
- **Supported platforms (8):** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/freecell-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` and 18 inline `expect` tests in `core/App.roc`)

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/freecell/core/main.roc
bash apps/freecell/program/build.sh
bash apps/freecell/web/build.sh
bash apps/freecell/stdio/build.sh
```

The layout follows the other card games here: the game lives in `core/App.roc`, and the `program/`, `web/` and `stdio/` adapters each wrap it.
