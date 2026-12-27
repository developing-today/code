# Roc Crazy Eights world

A two-to-four seat Crazy Eights world program for `id`, sharing the platform in
`../../examples/roc-world`. It is the shedding game of the hidden-information
suite (#21455), under the traditional name.

Each hand shuffles fifty-two cards from the host's seed and the hand number,
so every peer deals the same cards. Two seats get seven cards each, three or
four seats five each, and the next card starts the discard pile (an eight
there goes to the bottom of the stock instead). Play starts from the seat
after the last hand's starter. A seat plays a card that matches the suit to
follow or the rank of the top card, or any eight, which names the next suit.
A seat that cannot or will not play draws one card and may then play or pass;
once the stock is empty, a seat with no play passes. The first seat to empty
its hand scores the cards left in the other hands (eights 50, court cards 10,
aces 1, the rest their number). If every seat passes in a row with the stock
empty, the hand is blocked and the seat holding the least value scores
instead. The match ends when a seat reaches 100.

Inputs are `as 1` (a seat, or `as spectator`), `play 7H` (or `play 10h`),
`play 8S D` (an eight and the suit it names), `draw`, `pass`, `hint`, `cpu`,
`next` (deal the next hand once one is over), `new 3` (a new match for two to
four seats) and `reset`. The viewer acts for its own seat. `hint` suggests a
play for the viewer's seat from its own hand only (`HINT play 7H`, with a
named suit for an eight, or `HINT draw` / `HINT pass`). `cpu` toggles solo
play: the viewer's seat is the human seat (seat 1 for a spectator, who becomes
seat 1 when solo play is switched on) and every other seat is played by the
computer, which sheds its most valuable legal card that is not an eight,
plays an eight naming its most common remaining suit when it has no other
play, and otherwise draws once and then plays or passes. The computer acts
after the toggle and after each human play, draw, pass, `next`, `new` and
`reset` (the last three keep solo play on) until the human is to act or the
hand ends.

Every view is a projection for one viewer: a seat sees its own hand, and other
hands and the stock appear only as counts. Under the header a goal line shows
the target, the leading seat and its score, and whether cpu play is on; an
opponent down to one card is flagged with a `DANGER seat N has one card`
line, and every view ends with the button row
`[draw] [pass] [hint] [cpu] [next] [reset]`. The records carry the counts,
the scores and the journal, never a card in a hand or the stock. When a hand
is dealt, the journal publishes the SHA-256 of the shuffled deck; when it
ends, the journal reveals the deck and checks it against that commitment.

Records are published as JSON: the seats, hand number, phase, seat on turn,
top card, suit to follow, stock count, each seat's card count, the scores,
whether cpu play is on, the leading seat, the target, the commitment, the
viewer, the journal, and an `app_result` (`app_id` `eights`, `result_kind`
`match`, the seats as players, the winning seat or `in_progress`, and a
summary).

The snapshot is the one place that holds the hidden cards: `e8`, the seed,
seats, target, hand, turn, whether the seat on turn has drawn, the passes in a
row, the suit, the phase, the viewer and the scores, then the deck, stock,
pile and each hand as two-digit cards, then the journal, the last result, the
message and whether cpu play is on (`1` or `0`), split by `|`. A legacy
snapshot without the trailing cpu field restores with solo play off. A
snapshot play could not leave (a broken deck, a card twice, an empty pile, a
winner below the target) restores a new match.

Build with `bash program/build.sh`; test with
`roc test pkgs/id/apps/eights/game/main.roc`.

## Platforms and Build

Declared in `app.toml`:

- **Identity & Genres:** `id = "eights"`, `name = "Crazy Eights"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`
- **Program:** `[program]` (`kind = "roc-world"`, `source = "program/"`)
- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "text"`, `line_mode = true`
- **Web Interface:** `route = "/eights"`, `wasm_bundle = "web/eights-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` and 73 inline `expect` tests in `game/Game.roc`)

Build and check from `pkgs/id/apps/eights/` (note: `stdio/main.roc` exists, while `stdio/build.sh` is currently absent):

```sh
roc test game/main.roc
bash program/build.sh
bash web/build.sh
```
