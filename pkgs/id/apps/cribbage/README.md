# Cribbage (cribbage)

Two-seat Cribbage on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, played to 121 with a hidden crib, pegging and the show. Part of the card games in the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed>`.

## How a hand goes

1. Seats `p1` and `p2` each get six cards. `p1` deals the first hand and the deal alternates. The journal publishes the SHA-256 of the shuffled deck.
2. Each seat lays away two cards with `discard <card> <card>`. The four cards make the dealer's crib.
3. The next card of the deck is cut as the starter. A jack scores 2 for the dealer (his heels).
4. Pegging: the non-dealer leads, and the seats play in turn with `play <card>`, keeping the running count at 31 or below. A seat that cannot play says go, which is automatic: the other seat plays on, and when neither can, the last to play scores 1 and the count starts again from 0.
5. The show: the non-dealer's hand, then the dealer's hand, then the crib, each counted with the starter. The journal then reveals the deck and both original hands and checks the deck against its commitment.
6. The first seat to reach 121 wins at once, even in the middle of pegging or the show. A loser below 91 is skunked.

## Scoring

| During pegging                      | Points     |
| ----------------------------------- | ---------- |
| Count of 15                         | 2          |
| Count of 31                         | 2          |
| Pair, pair royal, double pair royal | 2, 6, 12   |
| Run of three or more (any order)    | its length |
| Go, or last card (when not 31)      | 1          |

| In the show                         | Points                   |
| ----------------------------------- | ------------------------ |
| Each combination making 15          | 2                        |
| Each pair                           | 2                        |
| Each run of three or more           | its length               |
| Four-card flush in the hand         | 4, or 5 with the starter |
| Crib flush (all five cards)         | 5                        |
| Jack of the starter's suit (nobs)   | 1                        |
| Jack cut as the starter (his heels) | 2 to the dealer          |

Aces are low. Court cards count 10.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`.

- A seat sees its own hand and, on its turn, its legal plays. The other hand appears only as a card count. A spectator sees no hand at all.
- The crib stays hidden until the show.
- Records carry counts, the starter once cut, the pegging, scores, the commitment and the journal, never a card still in a hand. The journal names cards only as they are played, in the show and in the reveal after the hand.
- A restore rebuilds the deal from the seed and the hand number, so the deck, the starter and the commitment are always the dealer's own. It refuses a snapshot that gives a seat a card it was not dealt, holds a card twice, or does not add up.

## Commands

| Command                 | Effect                                |
| ----------------------- | ------------------------------------- |
| `as p1\|p2\|spectator`  | Choose the viewer                     |
| `discard <card> <card>` | Lay two cards away to the crib        |
| `play <card>`           | Peg a card on your turn               |
| `new <seed>`            | Start a new match                     |
| `help`, `quit`          | Show the commands, or end the session |

Cards are written rank then suit, in either case: `AC`, `10D` or `TD`, `QS`, `5H`.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/cribbage/core/main.roc
bash apps/cribbage/program/build.sh
bash apps/cribbage/web/build.sh
bash apps/cribbage/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/cribbage/app.toml` (`id = "cribbage"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program]` `kind = "roc-world"` / `source = "program/"`, web adapter `route = "/cribbage"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/cribbage-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (28 `expect` checks via `roc test pkgs/id/apps/cribbage/core/main.roc`)
