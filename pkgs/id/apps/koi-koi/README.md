# Koi-Koi (koi-koi)

Koi-Koi on `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`, with the 48-card hanafuda deck, month matching, yaku, the koi-koi call and per-viewer hands. **Solo against a fair CPU is the default**: you are `p1`, the CPU is `p2`, and it replies inside the same update. `hotseat` switches to two humans. Part of the card games in the hidden-information game suite (#21455).

The app is pure: it reads no clock and no random source. Each round's deck is shuffled from the match seed and the round number, so the same commands give the same game on every platform. The deal seed is the world seed, or the number given to `new <seed> [rounds]`.

The CPU is deterministic and fair by construction: it judges only from its own hand and public information (the field, both captured piles, who has called koi-koi, the scores and card counts) — never your hand or the pile order, and it treats the drawn card as unknown. It weighs yaku points made, the value and yaku progress of a capture, denying you a card your captures show you need, and not discarding good cards to the field. On a yaku it banks a stop that wins the match, at 7 points or more, against your koi-koi call (where stopping doubles), or with few cards left; otherwise it calls koi-koi and gambles, including when stopping would still lose the match. `hint` gives you a suggested play or call from the same judgement.

## Cards

The deck has twelve months of four cards. A card is named by its month and a letter from its best card down, and views add its picture: `1a:crane`, `3a:curtain`, `9a:sake`, `11a:rainman`, `12d:paulownia`.

| Kind    | Cards                                                               |
| ------- | ------------------------------------------------------------------- |
| Brights | 1a crane, 3a curtain, 8a moon, 11a rain man, 12a phoenix            |
| Animals | 2a, 4a, 5a, 6a butterflies, 7a boar, 8b, 9a sake cup, 10a deer, 11b |
| Ribbons | poetry 1b 2b 3b, blue 6b 9b 10b, plain 4b 5b 7b 11c                 |
| Plain   | every other card; the sake cup also counts as plain                 |

## How a match goes

1. Seats `p1` and `p2` (solo: you and the CPU; hotseat: two humans switching with `as`). Each round deals eight cards to each seat and eight face up to the field; the other 24 are the draw pile. A deal that puts a whole month on the field is shuffled again.
2. The dealer moves first, `p1` in the first round. On a turn a seat plays a hand card. With one field card of its month it captures both; with two it names which one (`play 3c 3a`); with three it captures all four; with none the card joins the field. Then the top card of the pile is turned and matched the same way, taking the best card when two match.
3. A turn that makes or betters the seat's yaku stops play for a choice: `stop` scores the yaku and ends the round, `koikoi` plays on. A seat whose hand is empty stops at once. The view says what stopping banks and how many cards a koi-koi would risk it with, and warns when the other seat has called koi-koi or is one card from a yaku.
4. With no stop before both hands are empty, the round scores nothing.
5. The winner of a round deals the next; after a scoreless round the same seat deals again. A match is twelve rounds unless `new` asks for fewer, and the view always shows the goal and who leads. The higher total wins; equal totals tie. The end is a banner (`YOU WIN` / `CPU WINS` / `TIE` in solo), not a dead end: `next` starts a new match on the next seed, one round longer up to the full twelve, and `restart` replays the same seed, length and mode.

## Yaku

| Yaku                               | Points                     |
| ---------------------------------- | -------------------------- |
| Five brights                       | 10                         |
| Four brights without the rain man  | 8                          |
| Four brights with the rain man     | 7                          |
| Three brights without the rain man | 5                          |
| Curtain and sake cup               | 5                          |
| Moon and sake cup                  | 5                          |
| Boar, deer and butterflies         | 5, plus 1 per other animal |
| Three poetry ribbons               | 5, plus 1 per other ribbon |
| Three blue ribbons                 | 5, plus 1 per other ribbon |
| Five animals                       | 1, plus 1 per extra        |
| Five ribbons                       | 1, plus 1 per extra        |
| Ten plain cards                    | 1, plus 1 per extra        |

A stop is worth the yaku total, doubled at 7 points or more, and doubled again when the other seat had called koi-koi this round.

## Hidden information

Every view is a projection for one viewer, picked with `as p1`, `as p2` or `as spectator`.

- A seat sees its own hand. The field, the captured cards and each seat's yaku are public. Nobody sees the pile.
- In solo mode `as p2` would reveal the CPU's hand, so it hands the seat to a human instead: the match becomes hotseat (`solo` turns the CPU back on).
- Records carry the field, the captures, the yaku, card counts, scores, mode, leader and the journal, never a card in a hand or the pile; the recorded last message is a card-free status summary, so a hint or last round's play-by-play cannot leak a now-hidden card.
- A snapshot is the seed, the match length, the mode and the accepted moves (the CPU's included, since it moves through the same handler). Restore replays them, so every round is the one the seed dealt, and a move list that does not replay is refused. Snapshots from before the CPU have no mode and restore as the hotseat game they were.

## Commands

Every view ends with the button row `[Hint] [Koi-Koi] [Stop] [Next] [Restart] [Help]`; each label is a command the host controls can send as-is. Plain-word aliases are canonicalised before dispatch, so the move list and snapshots only ever hold the canonical verbs.

| Command                      | Effect                                                 |
| ---------------------------- | ------------------------------------------------------ |
| `play <card> [<field card>]` | Play a hand card, naming the field card when two match (aliases `lay`, `throw`, `discard`, `match`; a bare card name like `3a` also plays it) |
| `koikoi`                     | Play on after making a yaku (aliases `koi-koi`, `koi`, `call`) |
| `stop`                       | Score your yaku and end the round (aliases `bank`, `stand`) |
| `hint`                       | Suggest a play, or a stop/koi-koi call with what stopping banks (aliases `tip`, `suggest`) |
| `next`                       | After the match: a new match on the next seed, one round longer up to twelve (aliases `continue`, `again`) |
| `restart`                    | Replay the same seed, match length and mode (aliases `reset`, `rematch`) |
| `solo` / `hotseat`           | CPU in seat `p2` (the default) / both seats human (aliases `cpu`, `single` / `versus`, `two-player`, `2p`) |
| `as p1\|p2\|spectator`       | Choose the viewer (`as p2` in solo takes the seat over, hotseat) |
| `new [seed] [rounds]`        | Start a new match of 1 to 12 rounds, keeping the mode; bare `new` uses the next seed at the same length |
| `score`                      | Scores, round and leader (aliases `scores`, `status`)  |
| `help` / `quit`              | Show the commands / leave                              |

## Surfaces

- `program/` runs on `roc-world`.
- `web/` builds `web/koi-koi-web.wasm` for `roc-web-wasm`; the page buttons send `hint`, `koikoi`, `stop`, `next`, `restart` and `help`.
- `stdio/` reads one command per line and prints the viewer's table after each (`roc-stdio`).
- With `line_mode = true` and `default_surface = "semantic"` in `app.toml`, the line adapter also serves `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, and `roc-ssh`.

## Manifest contract (`app.toml`) and build

- **Identity:** `id = "koi-koi"`, `name = "Koi-Koi"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`
- **Program & web adapter:** `[program]` `kind = "roc-world"`, `source = "program/"`; `[interfaces.web]` `mode = "adapter"`, `route = "/koi-koi"`
- **Platforms & surface:** `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/koi-koi-web.wasm"`
- **Capabilities & purity:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` in `core/App.roc`, covered by 35 inline `expect` tests)
- **Build & test:** `roc test apps/koi-koi/core/main.roc`, `program/build.sh` (`program/koi-koi.wasm`), `web/build.sh` (`web/koi-koi-web.wasm`), and `stdio/build.sh` (`stdio/koi-koi-stdio`)
