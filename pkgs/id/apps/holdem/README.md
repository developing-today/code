# Texas Hold'em (holdem)

Texas Hold'em for 2 to 6 seats for `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), part of the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. Chips are play chips only; nothing in the app stands for money.

## How a match goes

1. Seats `p1` to `p6`, as many as the match has, start with the same stack, 1000 by default. The button moves clockwise each hand among seats with chips. The next two seats post blinds of 10 and 20; heads-up, the button posts the small blind and acts first before the flop.
2. Each seat gets two hole cards, and the journal publishes the SHA-256 of the shuffled deck.
3. A betting round runs before the flop, after the flop (three board cards), after the turn (one card) and after the river (one card).
4. The hand ends when one seat is left, which takes the pot without showing, or at the showdown, where each remaining seat's best five of its seven cards is compared.
5. When the hand ends, the journal reveals the deck and checks it against its commitment. The match ends when one seat holds every chip.

## Rules enforced

- Play goes clockwise, and only the seat on turn may act.
- A seat facing a bet may fold, call, raise or go all in; with no bet it may check, bet or go all in.
- A bet is at least the big blind. A raise adds at least the size of the last full raise. An all-in for less is always allowed and has to be called, but it does not reopen the raising.
- All-ins split the pot into side pots. Each is won by the best hand among the seats that paid into it, and a split gives the odd chip to the first winner left of the button.

## Hand ranking

From highest: straight flush, four of a kind, full house, flush, straight, three of a kind, two pair, pair, high card. The ace plays high, or low in the five-high straight. Kickers break ties within a category.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p6` or `as spectator`.

- A seat sees its own hole cards, the hand they make with the board, and its options on its turn.
- Other seats appear only as stacks, bets and state. A spectator sees no hole card at all.
- Records carry stacks, bets, the board, the pot, the commitment and the journal, never a hole card. Hands are named only when shown at the showdown and in the reveal after the hand.
- A restore rebuilds the deck from the seed and hand number, so the hole cards and the commitment are always the dealer's own, and refuses a snapshot whose chips do not add up to the starting stacks.

## Commands

| Command                        | Effect                                                     |
| ------------------------------ | ---------------------------------------------------------- |
| `as p1..p6\|spectator`         | Choose the viewer                                          |
| `fold`, `check`, `call`        | Act on your turn                                           |
| `bet <amount>`                 | Open the betting                                           |
| `raise <total>`                | Raise your bet to a new total                              |
| `allin`                        | Put in your whole stack                                    |
| `new <seed> [players] [stack]` | Start a match of 2 to 6 seats with stacks of 100 to 100000 |
| `help`, `quit`                 | Show the commands, or end the session                      |

## Manifest (`app.toml`)

- **App**: `id = "holdem"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`
- **Program**: `kind = "roc-world"`, `source = "program/"`
- **Web Interface**: `mode = "adapter"`, `route = "/holdem"`, `wasm_bundle = "web/holdem-web.wasm"`
- **Platforms & Capabilities**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `purity = "pure"`, `permissions = []`

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/holdem/core/main.roc
roc test apps/holdem/program/main.roc
bash apps/holdem/program/build.sh
bash apps/holdem/web/build.sh
bash apps/holdem/stdio/build.sh
```

## Manifest & Platforms

## Manifest and capabilities
Declared in [`app.toml`](app.toml) and implemented in [`core/App.roc`](core/App.roc):
- **Identity**: `id = "holdem"`, `name = "Texas Hold'em"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`.
- **Program & web adapter**: `[program]` (`kind = "roc-world"`, `source = "program/"`), `[interfaces.web]` (`mode = "adapter"`, `route = "/holdem"`).
- **Platforms**: `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/holdem-web.wasm"`.
- **Capabilities**: `purity = "pure"`, `permissions = []`; `core/App.roc` exports the 8-field `program` record (`init`, `update`, `view`, `layout`, `records`, `wants`, `snapshot`, `restore`) with `wants = |_model| "{}"` (accepted as an empty wants payload by `id_caps::world_caps::parse_wants`) and defines 31 inline `expect` checks.
- **Living specifications & stdio**: conforms to the [`roc-world` ABI](../../examples/roc-world/ABI.md) and [WANTS protocol](../../crates/id-caps/WANTS_PROTOCOL.md); `stdio/main.roc` binds `App.stdio_program`.
- **Manifest:** `pkgs/id/apps/holdem/app.toml` (`id = "holdem"`, `name = "Texas Hold'em"`, `version = "0.1.0"`, `route = "/holdem"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/holdem-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (31 `expect` checks via `roc test pkgs/id/apps/holdem/core/main.roc`)

## Solo play (2026-12-24)

`cpu` plays the seat on turn (own hand + public info only), `hint` advises the seat on turn privately, `next`/`rematch` starts a new match after the end. A declared button row in the view drives the default-controls deck, text box, and Quake terminal.
