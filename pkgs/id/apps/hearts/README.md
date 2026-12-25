# Hearts (hearts)

Four-seat Hearts for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, part of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform.

## How a match goes

1. Seats `n`, `e`, `s` and `w` each get 13 cards. The deal publishes the SHA-256 of the shuffled deck in the journal.
2. Each seat passes three cards: left on the first hand, right on the second, across on the third, and no pass on the fourth. The cycle then repeats.
3. The holder of the two of clubs leads it. Players follow suit when they can, and the highest card of the suit led takes the trick and leads the next.
4. Each heart taken is a point and the queen of spades is 13. A seat that takes all 26 shoots the moon, and every other seat takes 26 instead.
5. When the hand ends, the journal reveals the deck, every original hand and every pass, and checks the deck against its commitment.
6. The match ends when a seat reaches the target, 100 by default. The lowest score wins, and a tie shares the win.

## Rules enforced

- The first trick is led with the two of clubs, and takes no heart and no queen of spades unless a hand holds nothing else it may play.
- A seat must follow the suit led when it can.
- Hearts cannot be led until a heart has been played, unless the leader holds only hearts.

## Hidden information

Every view is a projection for one viewer, picked with `as n`, `as e`, `as s`, `as w` or `as spectator`.

- A seat sees its own hand, the cards it passed and received, and its legal plays on its turn.
- Other hands appear only as card counts. A spectator sees no hand at all.
- Records carry counts, scores, the open trick, the commitment and the journal, never a card still in a hand. The journal names cards only as they are played and in the reveal after the hand.
- A restore rebuilds the deal from the seed and hand number, so the deck and the commitment are always the dealer's own, and refuses a snapshot whose hands and trick do not hold each remaining card once.

## Commands

| Command                     | Effect                                                            |
| --------------------------- | ----------------------------------------------------------------- |
| `as n\|e\|s\|w\|spectator`  | Choose the viewer                                                 |
| `pass <card> <card> <card>` | Pass three cards during the passing phase                         |
| `play <card>`               | Play a card on your turn                                          |
| `new <seed> [target]`       | Start a new match; the target is 1 to 1000 points, 100 by default |
| `help`, `quit`              | Show the commands, or end the session                             |

Cards are written rank then suit, in either case: `2C`, `10D` or `TD`, `QS`, `AH`.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/hearts/core/main.roc
bash apps/hearts/program/build.sh
bash apps/hearts/web/build.sh
bash apps/hearts/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/hearts/app.toml` (`id = "hearts"`, `name = "Hearts"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"`, `source = "program/"`, `[interfaces.web] mode = "adapter"`, `route = "/hearts"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/hearts-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (15 `expect` checks via `roc test pkgs/id/apps/hearts/core/main.roc`)
