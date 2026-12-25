# Gin Rummy (gin-rummy)

Gin Rummy for one player against the CPU (`solo`) or two players hotseat, for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, part of the hidden-information game suite (#26244).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform.

## How a hand goes

1. Each player gets ten cards, and the next card starts the discard pile. The non-dealer may take that upcard or pass, then the dealer may. If both pass, the non-dealer draws from the stock.
2. On each turn a player draws, from the stock or the top of the discard pile, then discards. A card just taken from the discard pile cannot be thrown back the same turn.
3. A player can discard with `knock` when the ten cards left have 10 or less deadwood, or with `gin` when they have none. A knock with no deadwood counts as gin.
4. Both hands are shown. Unless the knocker has gin, the defender lays off cards that extend the knocker's melds.
5. The winner of the hand deals the next. When a discard leaves two cards in the stock, the hand is a wash and is dealt again by the same dealer.

## Melds and deadwood

Melds are sets of three or four cards of one rank and runs of three or more in one suit. Aces are low, so `QC KC AC` is not a run. Cards in no meld are deadwood: aces count 1, number cards their value, and faces 10.

The app always arranges each hand into the melds that leave the least deadwood. For the defender it tries both that arrangement and the one that saves the cards it can lay off, and keeps whichever leaves less deadwood after laying off.

## Scoring

| Result                                  | Points                                                 |
| --------------------------------------- | ------------------------------------------------------ |
| Knock, defender has more deadwood       | The knocker scores the difference                      |
| Undercut, defender has the same or less | The defender scores 25 plus the difference             |
| Gin                                     | The knocker scores 25 plus all the defender's deadwood |

The first player to reach the target, 100 by default, wins the match. The final totals add 100 for the game and 25 for every hand each player won.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`.

- A player sees their own hand and its best melds, the other player's card count, the stock count and the discard pile.
- A spectator sees no hand.
- Records carry hand sizes, the discard pile, scores and the journal, never a card in a hand. The journal shows both hands only when a hand ends.
- A restore rebuilds the deck from the seed and hand number and refuses a snapshot whose hands and discard pile are not exactly the cards dealt and drawn so far.

## Commands

| Command                      | Effect                                                      |
| ---------------------------- | ----------------------------------------------------------- |
| `solo [seed] [target]`       | New match as p1 against the CPU p2, which replies at once   |
| `duo`                        | Back to two-player hotseat as p1                            |
| `as p1\|p2\|solo\|spectator`  | Choose the viewer                                           |
| `hint`                       | Name the best throw, or whether taking the top discard pays |
| `take`, `pass`               | Take or pass the upcard; `take` later takes the top discard |
| `draw`                       | Draw from the stock                                         |
| `discard [card]`             | Discard to end your turn; no card throws your best          |
| `knock [card]`, `gin [card]` | Discard and end the hand; no card throws your best          |
| `new [seed] [target]`        | New match (target 10 to 1000); bare `new` restarts          |
| `help`, `quit`               | Show the commands, or end the session                       |

Cards are written rank then suit, in either case: `AC`, `7D`, `10H` or `TH`, `KS`.

The view declares buttons — `[Take] [Pass] [Draw] [Discard] [Knock] [Gin] [Hint] [New] [Solo]` — and text aliases (`grab`, `skip`, `stock`, `throw`, `cpu`, `again`, …) canonicalise to the same commands, producing the identical model. With 11 cards the view shows your melds plus the best throw and the deadwood it leaves; the score line shows how many points each player still needs, flagging match-point range at 25 or less. The CPU takes the top discard only when it cuts its deadwood and knocks earlier as the stock runs down toward the wash.

## Manifest metadata (`app.toml`)

- **App ID / Route:** `gin-rummy` (`Gin Rummy`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, route `/gin-rummy`)
- **Supported platforms (8):** `["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`
- **Surface & bundle:** `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/gin-rummy-web.wasm"`
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` and 23 inline `expect` tests in `core/App.roc`)

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/gin-rummy/core/main.roc
bash apps/gin-rummy/program/build.sh
bash apps/gin-rummy/web/build.sh
bash apps/gin-rummy/stdio/build.sh
```
