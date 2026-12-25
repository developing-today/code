# Oh Hell (oh-hell)

Oh Hell for 3 to 5 seats on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), with exact bids, trump from the up-card and per-viewer hands. Part of the card games in the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed>`.

## How a match goes

1. Seats `p1` to `p5` play clockwise, four by default. `seats <3-5>` changes the number before the first bid.
2. A match is 19 hands. Hand sizes climb from 1 card to 10 and fall back to 1. After the deal, the next card of the deck is turned up, and its suit is trump for the hand. The journal publishes the SHA-256 of the shuffled deck.
3. Starting left of the dealer, each seat bids once: the exact number of tricks it expects to take, from 0 to the hand size. Bids are public.
4. The seat left of the dealer leads. Players follow suit when they can, and any card may be led. The highest trump takes the trick, or the highest card of the suit led when no trump was played.
5. When the hand ends, each seat scores, and the journal reveals the deck and every original hand and checks the deck against its commitment. The deal moves one seat clockwise.
6. After the 19th hand the highest total wins. A tie is shared.

## Scoring

| Result                     | Points          |
| -------------------------- | --------------- |
| Seat takes exactly its bid | 10 plus the bid |
| Seat takes more or fewer   | 0               |

There is no rule against the bids adding up to the hand size.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p5` or `as spectator`.

- A seat sees its own hand and, on its turn, its legal plays.
- Other hands appear only as card counts. A spectator sees no hand at all.
- Records carry counts, the up-card, bids, tricks won, scores, the open trick, the commitment and the journal, never a card still in a hand. The journal names cards only as they are played and in the reveal after the hand.
- A restore rebuilds the deal from the seed, the seat count and the hand number, so the deck, the up-card and the commitment are always the dealer's own. It refuses a snapshot that gives a seat a card it was not dealt, holds a card twice, or does not add up.

## Commands

| Command                | Effect                                       |
| ---------------------- | -------------------------------------------- |
| `as p1..p5\|spectator` | Choose the viewer                            |
| `seats <3-5>`          | Set the number of seats before the first bid |
| `bid <0-hand size>`    | Bid on your turn during the bidding phase    |
| `play <card>`          | Play a card on your turn                     |
| `cpu`                  | CPU bids/plays the seat on turn (not your own turn), for solo play |
| `hint`                 | Suggest your bid/card, on your turn, once per hand |
| `next`                 | After the match: a win escalates (+1 seat, to 5), a loss retries the same seats, both on a fresh deal |
| `reset`                | Restart the same setup (seed, seats, viewer) at any point |
| `new <seed>`           | Start a new match with the same seats        |
| `help`, `quit`         | Show the commands, or end the session        |

Cards are written rank then suit, in either case: `2C`, `10D` or `TD`, `QS`, `AH`.

**Goal:** the highest total after hand 19 wins; an exact bid scores
10+bid, a miss 0. The view always shows a `GOAL:` line and a state-aware
button row — `Buttons: [Cpu] [Hint] [Help] [Reset]` during the match,
`Buttons: [Next] [Reset] [Help]` once it is over — plus a viewer-scoped
`DANGER:` line when your exact bid is gone, must be ducked home, or you
trail the leader in the final hand, and a `RESULT: YOU WIN` / `YOU LOSE`
line at the end. Button labels work verbatim; capitals, brackets,
one-letter keys (`c`/`h`/`n`/`r`), word numbers (`bid one`, `seats
three`) and capital seats (`as P2`) canonicalise to the same commands.
Empty, malformed, extra-argument and unknown input is always refused
with an `ERROR:` message, never silently ignored.

## Manifest and capabilities

Declared in [`app.toml`](app.toml) and implemented in [`core/App.roc`](core/App.roc):

- **Identity**: `id = "oh-hell"`, `name = "Oh Hell"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`.
- **Program & web adapter**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/oh-hell"`).
- **Platforms**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/oh-hell-web.wasm"`.
- **Capabilities**: `purity = "pure"`, `permissions = []`; `core/App.roc` exports `wants = |_model| "{}"` (accepted as an empty wants payload by `id_caps::world_caps::parse_wants`) and defines 19 inline `expect` checks.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/oh-hell/core/main.roc
bash apps/oh-hell/program/build.sh
bash apps/oh-hell/web/build.sh
bash apps/oh-hell/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/oh-hell/app.toml` (`id = "oh-hell"`, `version = "0.1.0"`, `route = "/oh-hell"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/oh-hell-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (19 `expect` checks via `roc test pkgs/id/apps/oh-hell/core/main.roc`)

Solo play (2026-12-24, hardened lane WK): `cpu` bids/plays the other
seats (it refuses your own turn), so one human can play against CPU
seats; `hint` suggests your bid/card on your turn, once per hand;
`next` after the match escalates a win (+1 seat) or retries a loss;
`reset` restarts the same setup. Button row is state-aware:
`Buttons: [Cpu] [Hint] [Help] [Reset]`, then
`Buttons: [Next] [Reset] [Help]`.
