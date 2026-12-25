# Pinochle (pinochle)

Four-seat partnership Pinochle on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh` (`default_surface = "semantic"` via `Ui.render_json`), played to 150 with the 48-card pinochle deck. Seats bid for the right to name trump, every seat shows its meld, and twelve tricks decide the counters. Part of the card games in the hidden-information game suite.

Solo is the default: you are `p1`, `p3` is your CPU partner and `p2`+`p4` are CPU opponents, acting inside `update` through the same move handlers as a human and judging only their own hand plus public facts (auction, trump, melds, the trick, scores) — never another seat's cards. `hotseat` switches to the four-human table (switch viewer with `as p1`..`p4`); `solo` switches back. The view shows the goal and leader, how far each side is from 150 (with a race warning inside 30), your hand strength and suggested bidding cap, and a contextual button row such as `[Bid 21] [Pass] [Hint]` or `[Play AS] ...` for the host controls deck, text box or terminal. When a side reaches 150 a win/lose banner shows and `next` starts a rematch; `restart` replays the same seed and mode.

The app is pure: it reads no clock and no random source. Each hand's deck is shuffled from the match seed and the hand number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed>`.

## How a hand goes

1. The deck holds two of every nine, jack, queen, king, ten and ace in the four suits. The ten ranks between the king and the ace.
2. `p1` and `p3` play against `p2` and `p4`. Each seat gets twelve cards. `p1` deals the first hand and the deal moves one seat on each hand.
3. The auction opens left of the dealer. `bid <points>` must be at least 20 and higher than the bid before it, and `pass` leaves the auction. It ends when one bid is left standing. When all four seats pass, the dealer is held to 20.
4. The winner of the auction names trump with `trump <suit>`. Every seat's meld is shown and scored, and the winner leads the first trick.
5. `play <card>` plays a card. Follow suit, and beat the best card of the suit led when you can. With none of that suit, play a trump, and beat the best trump when you can. Otherwise play anything. Of two equal cards the first one played wins.

In solo the CPU bids up to a cap from its own best meld and trump length (never outbidding its partner, stretching a little when the race to 150 is close), names trump from its own hand, and plays to cash aces, win counters cheaply, feed counters to a winning partner and shed low cards otherwise. `hint` uses the same judgement on your hand.

## Meld and scoring

| Meld                                                    | Single | Double |
| ------------------------------------------------------- | ------ | ------ |
| Run (ace, ten, king, queen, jack of trump)              | 15     | 150    |
| Aces around (an ace of each suit)                       | 10     | 100    |
| Kings around                                            | 8      | 80     |
| Queens around                                           | 6      | 60     |
| Jacks around                                            | 4      | 40     |
| Pinochle (queen of spades, jack of diamonds)            | 4      | 30     |
| Royal marriage (king and queen of trump, outside a run) | 4 each |        |
| Marriage (king and queen of another suit)               | 2 each |        |
| Dix (nine of trump)                                     | 1 each |        |

- Every ace, ten and king taken in a trick is a counter worth 1, and the last trick is worth 1 more, so a hand holds 25 counters.
- A side's meld counts only when it takes at least one trick.
- The side that won the auction scores its meld and counters when together they reach the bid, and loses the bid when they do not. The other side scores its meld and counters.
- A side at 150 or more wins. When both sides reach 150 on the same hand, the side that won the auction wins.

## Hidden information

Every view is a projection for one viewer, picked with `as p1` to `as p4` or `as spectator`. In solo, CPU hands cannot be viewed (`as p2` is refused); only `p1` and `spectator` are available.

- A seat sees its own hand. Other hands appear only as card counts. A spectator sees no hand at all. Play buttons name only the viewer's own legal cards, only on the viewer's turn.
- The auction, trump, every seat's meld, the trick in play, the last trick and the scores are public.
- Records name no card still held: only the cards of the trick in play and the last trick. The journal names no card, CPU move summaries omit played cards, and a hint is recorded only as given, never its contents.
- A snapshot is the seed, the accepted moves (CPU moves included) and the mode. A restore replays them, so every hand is always the one the seed dealt, and a move list that does not replay is refused. A legacy snapshot with no mode field restores as the hotseat game it was saved from.

## Commands

| Command                        | Effect                                                        |
| ------------------------------ | ------------------------------------------------------------- |
| `solo` (`cpu`)                 | You are `p1`; CPU plays `p2`, `p3` (partner) and `p4`        |
| `hotseat` (`multi`)            | Four human seats, switch viewer with `as`                     |
| `bid [points]` (`raise`)       | Bid in the auction; no points bids the minimum                |
| `pass` (`fold`)                | Leave the auction                                             |
| `trump <suit>` (`choose`, or just `hearts`) | Name trump after winning the auction             |
| `play <card>` (`throw`, or just the card)   | Play a card to the trick                         |
| `hint` (`advice`)              | Advice from your own hand: cap, trump, or a card to play      |
| `next` (`rematch`)             | After the match, start a rematch on the next seed, same mode  |
| `restart` / `reset`            | Replay the same seed, keeping mode and viewer                 |
| `as p1\|p2\|p3\|p4\|spectator` | Choose the viewer (solo: only `p1`/`spectator`)               |
| `score`, `status`              | Scores, leader and distance to 150                            |
| `new <seed>`                   | Start a new match, keeping mode and viewer                    |
| `help`, `quit`                 | Show the commands, or end the session                         |

Aliases canonicalise to the recorded `bid`/`pass`/`trump`/`play` move forms, so snapshots and replays stay canonical. Cards are written rank then suit, in either case: `AS`, `10H` or `TH`, `QS`, `9C`. Suits are `C`, `D`, `S`, `H` or their names.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/pinochle/core/main.roc
bash apps/pinochle/program/build.sh
bash apps/pinochle/web/build.sh
bash apps/pinochle/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/pinochle/app.toml` (`id = "pinochle"`, `version = "0.1.0"`, `route = "/pinochle"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/pinochle-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (30 `expect` checks via `roc test pkgs/id/apps/pinochle/core/main.roc`)
