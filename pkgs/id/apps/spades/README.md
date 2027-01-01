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

| Result                        | Points                                                  |
| ----------------------------- | ------------------------------------------------------- |
| Team takes at least its bid   | 10 per bid trick, plus 1 per overtrick (a bag)          |
| Team takes fewer than its bid | Minus 10 per bid trick                                  |
| Nil seat takes no trick       | Plus 100                                                |
| Nil seat takes any trick      | Minus 100, and those tricks count as bags               |
| Every 10 bags                 | Minus 100 per full ten, bag count drops by 10 each time |
| Hint (once per turn)          | Minus 5 to the hinting seat's team                      |

A team's bid is the sum of its seats' bids other than nil, and only those seats' tricks count toward it.

## Rules enforced

- Bids come in turn, from the seat left of the dealer, and must be 1 to 13 or nil.
- A seat must follow the suit led when it can.
- Spades cannot be led until a spade has been played, unless the leader holds only spades.

## Hidden information

Every view is a projection for one viewer, picked with `as n`, `as e`, `as s`, `as w` or `as spectator`.

- A seat sees its own hand, its partner's name, and its legal plays on its turn.
- Other hands appear only as card counts. A spectator sees no hand at all.
- Records carry counts, bids, tricks won, scores, bags, the open trick, the commitment and the journal, never a card still in a hand. The journal names cards only as they are played and in the reveal after the hand. A hint suggestion is redacted from records and from every other viewer's message.
- A restore rebuilds the deal from the seed and hand number, so the deck and the commitment are always the dealer's own, and refuses (with an explanatory fresh deal) a snapshot whose remaining cards do not belong to the seats they were dealt to, or whose trick order, turn, bid pattern, counts, winner/scores or journal shape is unreachable. Journal reveals must be the exact deal the seed produced for that finished hand, each journal trick line must be exactly the trick played at its position in the match (every card dealt to the seat that played it in that hand, so a finished hand's trick lines stay valid when those cards are held again in a later hand, and the current hands cannot be dressed up as an old trick), no other journal line or stored message may name a card still held (the stored message naming the public card just played must be exactly that play), a stored hint must be exactly the current CPU suggestion, and hand 1 cannot carry positive scores or bags (only hint charges move the score before a hand is scored). Legacy snapshots without the assist/abandon/home keys restore with those at zero/home = viewer; an idle snapshot is byte-identical to the legacy format.

## Commands

Commands are case-insensitive, with aliases `view`, `b`, `p`, `auto`, `suggest`, `rematch`, `restart`, `?` and `exit`; extra arguments are refused and a refused command changes no game state, not even the step count. The view declares one verbatim `Buttons: [...]` row whose bracketed texts are exact commands valid in the current state: bid choices or legal plays on your turn, `cpu` while waiting (no peek buttons), and `next`/`reset`/`help` when the match is over. `GOAL:`, `SCORE:` and `GRADE:` lines are always shown.

| Command                    | Effect                                                                                                                                  |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `as n\|e\|s\|w\|spectator` | Choose the viewer                                                                                                                       |
| `bid <1-13\|nil>`          | Bid on your turn during the bidding phase                                                                                               |
| `play <card>`              | Play a card on your turn                                                                                                                |
| `cpu`                      | Bid/play the current seat by CPU (assist for your home team; free for the opposing seats)                                               |
| `hint`                     | Suggest your bid/card on your turn, for -5 points and an assist                                                                         |
| `next`                     | After a finished match, rematch on the next seed; the target rises by 100 if your home team won and eases by 100 (floor 100) if it lost |
| `reset`                    | Restart the same seed/target/viewer setup                                                                                               |
| `new <seed> [target]`      | Start a new match; the target is 10 to 2000 points, 500 by default                                                                      |
| `help`, `quit`             | Show the commands, or end the session                                                                                                   |

Cards are written rank then suit, in either case: `2C`, `10D` or `TD`, `QS`, `AH`.

Invalid commands explain what was wrong and what to do instead, and change nothing. The viewer has a home seat: viewing another seat's hand, even via `spectator`, charges a peek assist to the home team, while returning home or spectating is free; CPU ducking sheds a non-winning card instead of trumping in over a partner or failing its own nil. Dynamic `DANGER` lines flag projected bags near 10, a nil alive or failed, a set or must-win-every-trick contract, and match point; pressure rises from hand 6. A finished match is graded (S/A/B/C/D/F) on margin, hands taken, the winning team's assists, abandoned matches and leftover bags, capped by target tier so a farmed 10-point match cannot grade like a 500-point one. Abandoning a started match with `new`/`reset`, or replaying a known deal with `reset` or by naming its seed again in `new`, counts against the grade; steps, assists, abandons and home carry across matches.

## Build and test

From `pkgs/id`, inside `nix develop`:

```sh
roc test apps/spades/core/main.roc
bash apps/spades/program/build.sh
bash apps/spades/web/build.sh
bash apps/spades/stdio/build.sh
```

## Manifest & Platforms

- **Manifest:** `pkgs/id/apps/spades/app.toml` (`id = "spades"`, `name = "Spades"`, `version = "0.1.0"`, `primary_genre = "card"`, `genres = ["card", "tabletop"]`, `[program] kind = "roc-world"` with `source = "program/"`, `[interfaces.web] mode = "adapter"` at `route = "/spades"`)
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh` (`default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/spades-web.wasm"`)
- **Purity & permissions:** `purity = "pure"`, `permissions = []` (`core/App.roc` `wants = |_model| "{}"`)
- **Entrypoints & tests:** `program/`, `web/`, `stdio/`, and `core/App.roc` (29 `expect` checks via `roc test pkgs/id/apps/spades/core/main.roc`)

Solo play: `cpu` bids/plays the current seat, so one human can play
against CPU seats (opposing cpu is free, home-team cpu and peeks count
as assists); `hint` suggests your bid/card on your turn for -5 points;
`next` rematches after this match ends (target escalating on a home
win, easing on a loss) and `reset` replays the same setup. The declared
`Buttons: [...]` row always lists exact commands valid now.

## Host ABI & Platform Contracts

- **Canonical ABI specs:** [`roc-world` ABI](../../examples/roc-world/ABI.md), [`roc-web-wasm` ABI](../../examples/roc-web-wasm/ABI.md), and [`roc-stdio` host](../../examples/roc-stdio/README.md)
- **Manifest (`app.toml`):** `id = "spades"`, `version = "0.1.0"`, `[program] kind = "roc-world"` (`source = "program/"`), `[interfaces.web] mode = "adapter"` (`route = "/spades"`), `default_surface = "semantic"`, `line_mode = true`, `wasm_bundle = "web/spades-web.wasm"`
- **Supported platforms:** `roc-world`, `roc-web-wasm`, `roc-stdio`, `roc-html`, `roc-gopher`, `roc-gemini`, `roc-telnet`, `roc-ssh`
- **Target bindings:** `program/main.roc` (`App.program` on `roc-world`), `web/main.roc` (`App.program` on `roc-web-wasm`), and `stdio/main.roc` (`App.stdio_program` on `roc-stdio`)
- **Purity & host wants:** `purity = "pure"`, `permissions = []`; `core/App.roc:176-177` declares `wants = |_model| "{}"` per [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and the [`roc-world` Capability Protocol](../../examples/roc-world/ABI.md#capability-protocol) (no host capability requests or runtime ABI drift)

## Manifest Drift Audit

- **Audited at:** `c93c01a5aef881bd9474e5d4afe0749a95900b07` (`2027-01-01T14:21:44Z` / `2027-01-01T08:21:44-06:00`, model `Gemini`)
- **Manifest check:** `app.toml` matches `core/App.roc` (`wants = |_model| "{}"` at lines 176–177, `purity = "pure"`, `permissions = []`), `program/main.roc`, `web/main.roc`, and `stdio/main.roc`.
- **Tests verified statically:** 29 inline `expect` checks in `core/App.roc` (0 code/manifest drift).
