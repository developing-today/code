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
`play 8S D` (an eight and the suit it names; suit words like `hearts` work
too), `draw`, `pass`, `hint`, `cpu`, `next` (deal the next hand once one is
over; after the match it rematches), `rematch`, `new 3` (a new match for two
to four seats, keeping the viewer where it fits), `reset` (redeal keeping
the seats, target, viewer and cpu setting) and `help`. Commands are
case-insensitive, a whole bracketed button label like `[play 5D]` works
exactly as typed, and aliases (`solo`, `deal`, `restart`, `?`) canonicalise
to the one command. Extra words are rejected with an explanation and cost
nothing: no turn, card or hint is consumed by invalid input. The viewer acts
for its own seat. `hint` suggests a play for the viewer's seat from its own
hand only (`HINT play 7H (2 left)`, with a named suit for an eight, or
`HINT draw` / `HINT pass`), at most three times per match so it cannot
autopilot a game; repeating the same hint before acting is free, and hints
spent count against the match grade. `cpu` toggles solo play: the viewer's
seat is the human seat (seat 1 for a spectator, who becomes seat 1 when solo
play is switched on) and every other seat is played by the computer, which
sheds its most valuable legal card that is not an eight, plays an eight
naming its most common remaining suit when it has no other play, and
otherwise draws once and then plays or passes. While solo play is on the
viewer is locked to the human seat, so `as` cannot peek at or play a
computer hand. The computer acts after the toggle and after each human
play, draw, pass, `next`, `new`, `reset` and `rematch` (the last four keep
solo play on) until the human is to act or the hand ends. When a match ends
the view grades the viewer (`GRADE seat 1 S (won by 101, hints used 0)`;
margin and hints decide a win's letter, closeness a loss's) and `rematch`
deals a new match at a target fifty higher (capped at 300) from the next
seed, so the deck just revealed in the journal is not dealt again.

Every view is a projection for one viewer: a seat sees its own hand, and other
hands and the stock appear only as counts. Under the header a
`GOAL first to 100; leader seat 1 score 0; cpu off; hints 3 left` line shows
the target, the leading seat and its score, whether cpu play is on and the
hints left; an opponent down to one card is flagged with a
`DANGER seat N has one card` line (and a leader within 25 of the target with
`DANGER seat N is X from the target`), and every view ends with a
state-aware `Buttons: [...]` row whose labels are complete commands that
work exactly as typed: on the viewer's turn its legal plays (an eight
carrying the suit it would name) plus `[draw]` or `[pass]`, `[hint]` while
any remain, `[cpu] [help] [reset]`; off turn the seat switches; a finished
hand `[next]`, a finished match `[rematch]`. The records carry the counts,
the scores and the journal, never a card in a hand or the stock. When a hand
is dealt, the journal publishes the SHA-256 of the shuffled deck; when it
ends, the journal reveals the deck and checks it against that commitment.

Records are published as JSON: the seats, hand number, phase, seat on turn,
top card, suit to follow, stock count, each seat's card count, the scores,
whether cpu play is on, the hints left, the grade once the match is over,
the leading seat, the target, the commitment, the
viewer, the journal, and an `app_result` (`app_id` `eights`, `result_kind`
`match`, the seats as players, the winning seat or `in_progress`, and a
summary).

The snapshot is the one place that holds the hidden cards: `e8`, the seed,
seats, target, hand, turn, whether the seat on turn has drawn, the passes in a
row, the suit, the phase, the viewer and the scores, then the deck, stock,
pile and each hand as two-digit cards, then the journal, the last result, the
message, whether cpu play is on (`1` or `0`) and the hints used, split by
`|`. A legacy snapshot without the trailing hints field restores with no
hints used, and without the cpu field too, with solo play off. A snapshot
play could not leave (a deck the seed and hand number do not shuffle to, a
card twice, an empty pile, a suit that does not match the top card, a target
no match or rematch sets, a phase the hands and passes disagree with, a
winner below the target, or message/journal text with injected lines)
restores a new match.

Build with `bash program/build.sh`; test with
`roc test pkgs/id/apps/eights/game/main.roc`.

## Platforms and Build

Declared in `app.toml`:

- **Identity & Genres:** `id = "eights"`, `name = "Crazy Eights"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`
- **Program:** `[program]` (`kind = "roc-world"`, `source = "program/"`)
- **Platforms (8):** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Surface & Input:** `default_surface = "text"`, `line_mode = true`
- **Web Interface:** `[interfaces.web]` `mode = "adapter"`, `route = "/eights"`, `wasm_bundle = "web/eights-web.wasm"`
- **Purity & Permissions:** `purity = "pure"`, `permissions = []` (matches `wants = |_model| "{}"` at `game/Game.roc:865` and 103 inline `expect` tests in `game/Game.roc`)

Build and check from the repository root using the pinned `pkgs/id` Nix development shell:

```sh
nix develop ./pkgs/id --command roc test pkgs/id/apps/eights/game/main.roc  # 103 inline expect checks in game/Game.roc
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/eights && bash program/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/eights && bash web/build.sh'
nix develop ./pkgs/id --command bash -c 'cd pkgs/id/apps/eights && bash stdio/build.sh'
```

## Host ABI & Platform Contracts

- **Canonical specs:** [`roc-world/ABI.md`](../../examples/roc-world/ABI.md), [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md), [`roc-stdio/README.md`](../../examples/roc-stdio/README.md), and [`id-caps/WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md).
- **Platform bindings:**
  - `program/main.roc` binds `Game.program` (`game/Game.roc:83`) to `../../../examples/roc-world/platform.roc`.
  - `web/main.roc` binds `Game.program` (`game/Game.roc:83`) to `../../../examples/roc-web-wasm/platform.roc` (`wasm_bundle = "web/eights-web.wasm"`).
  - `stdio/main.roc` binds `Inspect.stdio_resettable(Game.program)` via `id-midway-kit` to `../../../examples/roc-stdio/platform.roc`.
- **Manifest & capability parity (`app.toml` vs `game/Game.roc`):**
  - `supported = ["roc-world", "roc-web-wasm", "roc-stdio", "roc-html", "roc-gopher", "roc-gemini", "roc-telnet", "roc-ssh"]`, `default_surface = "text"`, `line_mode = true`.
  - `purity = "pure"` and `permissions = []` match `wants` (`game/Game.roc:864-865`, `wants = |_model| "{}"`), with zero runtime capability requests and 103 inline `expect` checks in `game/Game.roc`.
