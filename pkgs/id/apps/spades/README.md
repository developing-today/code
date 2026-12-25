# Spades (spades)

Four-seat partnership Spades for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, part of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform.

## How a match goes

1. Seats `n`, `e`, `s` and `w` each get 13 cards. `n` and `s` play as team `ns` against `e` and `w` as team `ew`. The deal rotates clockwise, and the journal publishes the SHA-256 of the shuffled deck.
2. Starting left of the dealer, each seat bids once: a number of tricks from 1 to 13, or `nil` for none. Bids are public.
3. The seat left of the dealer leads. Players follow suit when they can. The highest spade takes the trick, or the highest card of the suit led when no spade was played.
4. When the hand ends, each team scores, and the journal reveals the deck and every original hand and checks the deck against its commitment.
5. The match ends when a team reaches the target, 500 by default, and is ahead. A tie at the target plays another hand.

## Scoring

| Result                        | Points                                         |
| ----------------------------- | ---------------------------------------------- |
| Team takes at least its bid   | 10 per bid trick, plus 1 per overtrick (a bag) |
| Team takes fewer than its bid | Minus 10 per bid trick                         |
| Nil seat takes no trick       | Plus 100                                       |
| Nil seat takes any trick      | Minus 100, and those tricks count as bags      |
| Every 10 bags                 | Minus 100, and the bag count drops by 10       |

A team's bid is the sum of its seats' bids other than nil, and only those seats' tricks count toward it.

## Rules enforced

- Bids come in turn, from the seat left of the dealer, and must be 1 to 13 or nil.
- A seat must follow the suit led when it can.
- Spades cannot be led until a spade has been played, unless the leader holds only spades.

## Hidden information

Every view is a projection for one viewer, picked with `as n`, `as e`, `as s`, `as w` or `as spectator`.

- A seat sees its own hand, its partner's name, and its legal plays on its turn.
- Other hands appear only as card counts. A spectator sees no hand at all.
- Records carry counts, bids, tricks won, scores, bags, the open trick, the commitment and the journal, never a card still in a hand. The journal names cards only as they are played and in the reveal after the hand.
- A restore rebuilds the deal from the seed and hand number, so the deck and the commitment are always the dealer's own, and refuses a snapshot whose hands and trick do not hold each remaining card once.

## Commands

| Command                    | Effect                                                             |
| -------------------------- | ------------------------------------------------------------------ |
| `as n\|e\|s\|w\|spectator` | Choose the viewer                                                  |
| `bid <1-13\|nil>`          | Bid on your turn during the bidding phase                          |
| `play <card>`              | Play a card on your turn                                           |
| `new <seed> [target]`      | Start a new match; the target is 10 to 2000 points, 500 by default |
| `help`, `quit`             | Show the commands, or end the session                              |

Cards are written rank then suit, in either case: `2C`, `10D` or `TD`, `QS`, `AH`.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/spades/core/main.roc
bash apps/spades/program/build.sh
bash apps/spades/web/build.sh
bash apps/spades/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/spades/app.toml` (`id = "spades"`, `version = "0.1.0"`, `route = "/spades"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/spades-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (13 `expect` checks via `roc test pkgs/id/apps/spades/core/main.roc`)

Solo play (2026-12-24): `cpu` bids/plays the current seat, so one human
can play against CPU seats; `hint` suggests your bid/card on your turn;
`next` starts a new match after this one ends. Button row:
`[Cpu] [Hint] [Next] [Help]`.
